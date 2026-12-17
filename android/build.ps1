param([string]$Sdk = $env:ANDROID_HOME, [switch]$Unsigned)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$Sdk) { $Sdk = $env:ANDROID_SDK_ROOT }
if (!$Sdk) { throw 'Set ANDROID_HOME or pass -Sdk with the Android SDK directory.' }
$root = Split-Path -Parent $PSScriptRoot
$tools = Join-Path $Sdk 'build-tools\35.0.0'
$platform = Join-Path $Sdk 'platforms\android-35\android.jar'
$version = [version](Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
$code = $version.Major * 10000 + $version.Minor * 100 + $version.Build
$outDir = Join-Path $root 'target\android'
$work = Join-Path $outDir ([guid]::NewGuid().ToString('N'))
$classes = Join-Path $work 'classes'
$dex = Join-Path $work 'dex'
New-Item -ItemType Directory -Path $classes,$dex -Force | Out-Null
function Test-LithoBuildStep { if ($LASTEXITCODE -ne 0) { throw "Android build failed with code $LASTEXITCODE" } }
$ndkBin = Join-Path $Sdk 'ndk\27.2.12479018\toolchains\llvm\prebuilt\windows-x86_64\bin'
if (!(Test-Path "$ndkBin\clang.exe")) { throw 'Install Android NDK 27.2.12479018.' }
$targets = @{
    'arm64-v8a' = 'aarch64-linux-android'
    'armeabi-v7a' = 'armv7-linux-androideabi'
    'x86_64' = 'x86_64-linux-android'
    'x86' = 'i686-linux-android'
}
foreach ($abi in $targets.Keys) {
    $target = $targets[$abi]
    $triple = $target.Replace('armv7-', 'armv7a-')
    $libDir = Join-Path $work "lib\$abi"
    New-Item -ItemType Directory -Path $libDir | Out-Null
    & cargo rustc --locked --release --manifest-path "$root\mobile\Cargo.toml" --target-dir "$root\mobile\target" --target $target --lib -- -C "linker=$ndkBin\clang.exe" -C "link-arg=--target=${triple}26" -C 'link-arg=-Wl,-z,max-page-size=16384'
    Test-LithoBuildStep
    Copy-Item -LiteralPath "$root\mobile\target\$target\release\liblitho_mobile.so" -Destination $libDir
}
$files = @(Get-ChildItem "$PSScriptRoot\src" -Recurse -Filter '*.java' -File | ForEach-Object FullName)
& javac -encoding UTF-8 --release 8 -classpath $platform -d $classes $files
Test-LithoBuildStep
& jar cf "$work\classes.jar" -C $classes .
Test-LithoBuildStep
& "$tools\d8.bat" --release --min-api 26 --lib $platform --output $dex "$work\classes.jar"
Test-LithoBuildStep
& "$tools\aapt2.exe" compile --dir "$PSScriptRoot\res" -o "$work\resources.zip"
Test-LithoBuildStep
New-Item -ItemType Directory "$work\assets" | Out-Null
Copy-Item -LiteralPath "$root\vscode\media\panda.png" -Destination "$work\assets\panda.png"
& "$tools\aapt2.exe" link "$work\resources.zip" -A "$work\assets" -I $platform --manifest "$PSScriptRoot\AndroidManifest.xml" --min-sdk-version 26 --target-sdk-version 35 --version-code $code --version-name "$version" -o "$work\base.apk"
Test-LithoBuildStep
& jar uf "$work\base.apk" -C $dex classes.dex -C $work lib
Test-LithoBuildStep
& "$tools\zipalign.exe" -P 16 -f 4 "$work\base.apk" "$work\aligned.apk"
Test-LithoBuildStep
if ($Unsigned) {
    & "$tools\zipalign.exe" -c -P 16 4 "$work\aligned.apk"
    Test-LithoBuildStep
    Write-Output "Verified unsigned APK at $work\aligned.apk"
    return
}
$signDir = Join-Path $HOME '.lithocode-signing'
New-Item -ItemType Directory -Force -Path $signDir | Out-Null
$acl = Get-Acl -LiteralPath $signDir
$acl.SetAccessRuleProtection($true,$false)
$identity = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
$rule = [System.Security.AccessControl.FileSystemAccessRule]::new($identity,'FullControl','ContainerInherit,ObjectInherit','None','Allow')
$acl.SetAccessRule($rule)
if (!(Get-Acl -LiteralPath $signDir).AreAccessRulesProtected) { Set-Acl -LiteralPath $signDir -AclObject $acl }
$keystore = Join-Path $signDir 'release.jks'
$passwordFile = Join-Path $signDir 'password.txt'
if (!(Test-Path $passwordFile)) {
    if (Test-Path $keystore) { throw 'Recover the existing release password before signing.' }
    $bytes = New-Object byte[] 48
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
    [IO.File]::WriteAllText($passwordFile,[Convert]::ToBase64String($bytes),[Text.Encoding]::ASCII)
}
if (!(Test-Path $keystore)) {
    & keytool -genkeypair -noprompt -keystore $keystore -storepass:file $passwordFile -alias lithocode -dname 'CN=Lithocode Release' -keyalg RSA -keysize 3072 -validity 10000
    Test-LithoBuildStep
}
$signed = Join-Path $outDir "lithocode-$version.apk"
& "$tools\apksigner.bat" sign --ks $keystore --ks-key-alias lithocode --ks-pass "file:$passwordFile" --out $signed "$work\aligned.apk"
Test-LithoBuildStep
& "$tools\apksigner.bat" verify --verbose $signed
Test-LithoBuildStep
Write-Output "Built and verified $signed"
