//! Portable mobile client protocol. Native hosts own TLS, UI and credential storage.
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, &'static str>;
const ADDRESS: &str = "Enter your Tailscale HTTPS origin including the port.";

fn route(address: &str, token_len: u64) -> Result<(&str, bool)> {
    let origin = address.strip_suffix('/').unwrap_or(address);
    let authority = origin.strip_prefix("https://").ok_or(ADDRESS)?;
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (
            h,
            p.parse::<u16>()
                .ok()
                .filter(|n| *n > 0 && n.to_string() == p)
                .ok_or(ADDRESS)?,
        ),
        None => (authority, 443),
    };
    if !host.ends_with(".ts.net")
        || host.len() > 253
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(ADDRESS);
    }
    match (port, token_len) {
        (8443, 0) => Ok((origin, true)),
        (8443, _) => Err("Clear the token for direct model access on 8443."),
        (_, 0..32) => Err("Check the pairing token."),
        _ => Ok((origin, false)),
    }
}

fn bridge_answer(reply: &Value) -> Result<String> {
    let mut answer = reply["answer"]
        .as_str()
        .ok_or("Invalid bridge reply.")?
        .to_owned();
    if let Some(tools) = reply["tools"].as_array() {
        for tool in tools.iter().take(8) {
            let Some(name @ ("read_file" | "list_files" | "search" | "image_gen" | "video_gen")) =
                tool["name"].as_str()
            else {
                continue;
            };
            let Some(content) = tool["content"].as_str() else {
                continue;
            };
            let status = if tool["isError"] == true {
                " (failed)"
            } else {
                ""
            };
            answer.push_str(&format!("\n\nTool: {name}{status}\n"));
            let end = content.floor_char_boundary(4096);
            answer.extend(content[..end].chars().filter(|c| {
                matches!(c, '\n' | '\t')
                    || !(c.is_control()
                        || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
            }));
            if end < content.len() || tool["truncated"] == true {
                answer.push_str("\n[truncated]");
            }
        }
    }
    Ok(answer)
}

#[test]
fn bridge_tools_are_bounded_and_optional() {
    assert_eq!(bridge_answer(&json!({"answer":"ok"})).unwrap(), "ok");
    let shown=bridge_answer(&json!({"answer":"ok","tools":[{"name":"search","content":"\u{202e}hit","truncated":true},{"name":"unknown","content":"hidden"}]})).unwrap();
    assert_eq!(shown, "ok\n\nTool: search\nhit\n[truncated]");
}

fn dispatch(input: &Value) -> Result<Value> {
    let (origin, direct) = route(
        input["address"].as_str().ok_or(ADDRESS)?,
        input["tokenLength"]
            .as_u64()
            .ok_or("Missing token length")?,
    )?;
    let prompt = input["prompt"].as_str().ok_or("Missing prompt")?;
    let mut history = if direct && input["state"]["origin"] == origin {
        input["state"]["messages"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    if let Some(reply) = input.get("reply") {
        let answer = if direct {
            reply["content"]
                .as_array()
                .ok_or("Invalid model reply.")?
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<String>()
        } else {
            bridge_answer(reply)?
        };
        if answer.trim().is_empty() {
            return Err("No visible model reply.");
        }
        if direct {
            history.push(json!({"role":"user","content":prompt}));
            history.push(json!({"role":"assistant","content":answer}));
            while history.len() > 16
                || serde_json::to_vec(&history)
                    .map_err(|_| "Invalid conversation")?
                    .len()
                    > 64000
            {
                history.drain(..2.min(history.len()));
            }
        }
        let model = if direct {
            if let Some(m) = input
                .get("model")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                m.to_string()
            } else {
                input
                    .get("health")
                    .and_then(|h| h["model"].as_str())
                    .unwrap_or("local")
                    .to_string()
            }
        } else {
            reply["model"].as_str().unwrap_or("bridge").to_string()
        };
        return Ok(
            json!({"answer":answer,"state":{"origin":origin,"messages":history},"model":model}),
        );
    }
    let image = input["image"].as_str();
    if image.is_some_and(|s| s.len() > 9_786_712) {
        return Err("Image too large.");
    }
    if !direct {
        let mut body =
            json!({"prompt":prompt,"session":input["session"].as_str().ok_or("Missing session")?});
        if let Some(data) = image {
            body["image"] = json!(data);
        }
        if let Some(model) = input
            .get("model")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            body["model"] = json!(model);
        }
        if let Some(ckpt) = input
            .get("checkpoint")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            body["checkpoint"] = json!(ckpt);
        }
        return Ok(json!({"url":format!("{origin}/turn"),"body":body}));
    }
    let Some(health) = input.get("health") else {
        return Ok(json!({"url":format!("{origin}/health")}));
    };
    if health["loaded"] != true {
        return Err("Wait for the model to load.");
    }
    let model = if let Some(m) = input
        .get("model")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        m
    } else {
        health["model"].as_str().ok_or("Missing model name")?
    };
    let mut blocks = Vec::new();
    if let Some(data) = image {
        blocks.push(
            json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":data}}),
        );
    }
    blocks.push(json!({"type":"text","text":prompt}));
    history.push(json!({"role":"user","content":blocks}));
    Ok(
        json!({"url":format!("{origin}/v1/messages"),"body":{"model":model,"messages":history,
        "max_tokens":4096,"stream":false,"thinking":{"type":"disabled"}}}),
    )
}

pub fn process(request: &str) -> String {
    serde_json::from_str(request)
        .map_err(|_| "Invalid mobile request")
        .and_then(|v| dispatch(&v))
        .unwrap_or_else(|message| json!({"error":message}))
        .to_string()
}

#[cfg(not(target_os = "ios"))]
mod android {
    use jni::{
        JNIEnv,
        objects::{JClass, JString},
        sys::jstring,
    };
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_lithocode_MobileCore_process(
        mut env: JNIEnv,
        _class: JClass,
        request: JString,
    ) -> jstring {
        let Ok(input) = env.get_string(&request) else {
            return std::ptr::null_mut();
        };
        let input: String = input.into();
        match env.new_string(super::process(&input)) {
            Ok(output) => output.into_raw(),
            Err(_) => std::ptr::null_mut(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Build synthetic hostnames from the public suffix without embedding a device address.
    fn fixture(template: &str) -> String {
        template.replace(".invalid", ".ts.net")
    }
    fn direct() -> Value {
        json!({"address":fixture("https://pc.example.invalid:8443"),"tokenLength":0,"prompt":"hello"})
    }
    #[test]
    fn rejects_unsafe_urls_and_misrouted_tokens() {
        for addr in [
            fixture("http://pc.invalid"),
            fixture("https://pc.invalid@evil.invalid"),
            fixture("https://evil.com/a.invalid"),
            fixture("https://pc.invalid:8443/turn"),
            fixture("https://pc.invalid?x"),
            fixture("https://pc.invalid:08443"),
            fixture("https://pc.invalid#x"),
            fixture("https://pc.invalid.evil.com"),
            fixture("https://pc.invalid:0"),
        ] {
            assert!(route(&addr, 40).is_err(), "{addr}");
        }
        assert!(route(&fixture("https://pc.invalid:8443"), 32).is_err());
        assert!(route(&fixture("https://pc.invalid:8446"), 31).is_err());
    }
    #[test]
    fn bridge_keeps_session_and_image_out_of_history() {
        let mut v = json!({"address":fixture("https://pc.invalid:8446/"),"session":"abc","prompt":"hi","image":"png","tokenLength":44});
        let request = dispatch(&v).unwrap();
        assert_eq!(request["url"], fixture("https://pc.invalid:8446/turn"));
        assert_eq!(
            request["body"],
            json!({"session":"abc","prompt":"hi","image":"png"})
        );
        v["reply"] = json!({"answer":"yes"});
        assert_eq!(dispatch(&v).unwrap()["state"]["messages"], json!([]));
    }
    #[test]
    fn direct_health_images_and_scoped_history() {
        let mut v = direct();
        assert!(
            dispatch(&v).unwrap()["url"]
                .as_str()
                .unwrap()
                .ends_with("/health")
        );
        v["health"] = json!({"loaded":false});
        assert!(dispatch(&v).is_err());
        v["health"] = json!({"loaded":true,"model":"m"});
        v["image"] = json!("png");
        assert_eq!(
            dispatch(&v).unwrap()["body"]["messages"][0]["content"][0]["source"]["data"],
            "png"
        );
        v["reply"] = json!({"content":[{"type":"thinking","text":"hidden"},{"type":"text","text":"a"},{"type":"text","text":"b"}]});
        for _ in 0..10 {
            let r = dispatch(&v).unwrap();
            assert_eq!(r["answer"], "ab");
            assert_eq!(r["model"], "m");
            v["state"] = r["state"].clone();
        }
        assert_eq!(v["state"]["messages"].as_array().unwrap().len(), 16);
        assert!(!v["state"].to_string().contains("png"));
        v.as_object_mut().unwrap().remove("reply");
        v["address"] = json!(fixture("https://other.invalid:8443"));
        assert_eq!(
            dispatch(&v).unwrap()["body"]["messages"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    #[test]
    fn errors_are_structured() {
        assert!(process("bad").contains("error"));
        let mut v = direct();
        v["reply"] = json!({"content":[]});
        assert!(dispatch(&v).is_err());
    }
}

#[cfg(test)]
mod image_gen_bridge_tests {
    use super::*;

    #[test]
    fn bridge_answer_shows_image_gen() {
        let reply = json!({"answer":"ok","tools":[{"name":"image_gen","content":"Saved generated/a.png (10 bytes). Show it to the user with the path."}]});
        let shown = bridge_answer(&reply).unwrap();
        assert!(shown.contains("Tool: image_gen"));
        assert!(shown.contains("Saved generated/a.png"));
    }
}
