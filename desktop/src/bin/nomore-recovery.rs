use fokus::{query, SOCKET};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::NSString;
use serde_json::json;
use std::{env, os::unix::net::UnixStream, process::Command, thread, time::Duration};

fn main() -> std::io::Result<()> {
    let exe = env::current_exe()?.canonicalize()?;
    let bundle = exe.ancestors().nth(3).filter(|path| {
        path.extension().is_some_and(|ext| ext == "app")
            && path.join("Contents/MacOS/Nomore").is_file()
    });
    let Some(bundle) = bundle else { return Ok(()) };
    let request = json!({"type":"strictStatus"});

    loop {
        let strict = UnixStream::connect(SOCKET)
            .ok()
            .and_then(|stream| query(stream, &request).ok())
            .is_some_and(|status| {
                status["strictActive"].as_bool().unwrap_or_else(|| {
                    status["strictUntil"]
                        .as_i64()
                        .is_some_and(|end| end > chrono::Local::now().timestamp())
                })
            });
        if strict {
            let running = autoreleasepool(|_| {
                let id = NSString::from_str("io.github.rezayov.nomore");
                !NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).is_empty()
            });
            if !running {
                if let Err(error) = Command::new("/usr/bin/open")
                    .args(["-g", "-a"])
                    .arg(bundle)
                    .args(["--args", "--recovered"])
                    .status()
                {
                    eprintln!("Could not reopen Nomore: {error}");
                }
            }
        }
        thread::sleep(Duration::from_secs(if strict { 5 } else { 20 }));
    }
}
