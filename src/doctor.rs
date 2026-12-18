use serde_json::{Value, json};

/// Local checks only. Never serialize environment values, paths or error text.
pub fn report() -> Value {
    let cwd = std::env::current_dir();
    json!({
        "version":env!("CARGO_PKG_VERSION"),
        "claudeBilling":crate::cloud::claude_billing(false),
        "os":std::env::consts::OS,
        "arch":std::env::consts::ARCH,
        "modelConfigValid":crate::api::Basalt::new().is_ok(),
        "policyValid":cwd.is_ok_and(|root|crate::policy::Policy::load(&root).is_ok()),
        "interactive":std::io::IsTerminal::is_terminal(&std::io::stdin()),
        "offline":true
    })
}
