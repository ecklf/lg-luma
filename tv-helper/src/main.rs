#[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
#[path = "../../src/webos-compat.rs"]
mod webos_compat;
use luma_tv_helper::{
    files, home, input, shortcut,
    system::{System, Tv},
    uninstall,
};
use serde_json::Value;
fn run() -> luma_tv_helper::Result<Value> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == "--help") {
        println!(
            "luma-helper: home COMMAND [APP_DIR] [HOME_ID] | read-app-icon JSON | scan-widgets JSON | capture-display | uninstall-app ID | tv-input COMMAND [APP_DIR] | button-mapper BASE64 | shortcut hold COLOR | shortcut replace BUTTON | shortcut replace-ir BUTTON | shortcut replace-both BUTTON | shortcut-setting status|off|BUTTON|diagnose|pause-python|pause-inputhook|pause-both|restore"
        );
        return Ok(serde_json::json!({"returnValue":true}));
    }
    if args == ["shortcut", "buttons"] {
        return Ok(
            serde_json::json!({"returnValue":true,"buttons":magic_mapper_webos::core::BUTTONS.iter().map(|(_,name)|name).collect::<Vec<_>>()}),
        );
    }
    // Host builds compile all operations for fixtures, but cannot mutate a developer machine.
    if !cfg!(all(
        feature = "webos",
        target_os = "linux",
        target_arch = "arm"
    )) {
        return Err("TV helper commands require an ARM webOS build".into());
    }
    let arg = |i| {
        args.get(i)
            .map(String::as_str)
            .ok_or_else(|| "Missing helper argument".to_string())
    };
    let sys = Tv;
    match arg(0)? {
        "capture-display" if args.len() == 1 => luma_tv_helper::capture::display(&sys),
        "scan-widgets" if args.len() == 2 => {
            luma_tv_helper::system::root(&sys)?;
            let ids: Vec<String> = serde_json::from_str(arg(1)?).map_err(|e| e.to_string())?;
            Ok(
                serde_json::json!({"returnValue":true,"widgets":luma_tv_helper::widgets::scan(&ids)}),
            )
        }
        "read-app-icon" => {
            luma_tv_helper::system::root(&sys)?;
            let source = serde_json::from_str(arg(1)?).map_err(|e| e.to_string())?;
            files::read_icons(&sys, &source)
        }
        "uninstall-app" => Ok(uninstall::remove(arg(1)?, sys.uid())),
        "home" => home::dispatch(
            &sys,
            arg(1)?,
            args.get(2).map(String::as_str),
            args.get(3).map(String::as_str),
        ),
        "button-mapper" if args.len() == 2 => Ok(
            luma_tv_helper::shortcut_setting::mapper::reply_to(&sys, arg(1)?),
        ),
        "mapper-daemon" if args.len() == 1 => {
            luma_tv_helper::shortcut_setting::mapper::daemon(&sys)
        }
        "mapper-start" if args.len() == 1 => luma_tv_helper::shortcut_setting::mapper::boot(&sys),
        "shortcut" if args.len() == 3 => shortcut::run(&sys, arg(1)?, arg(2)?),
        #[cfg(unix)]
        "shortcut-setting" if args.len() == 2 => {
            luma_tv_helper::shortcut_setting::setting(&sys, arg(1)?)
        }
        #[cfg(unix)]
        "shortcut-worker" if args.len() == 2 => {
            luma_tv_helper::shortcut_setting::worker(&sys, arg(1)?)
        }
        "tv-input" => {
            let directory = args
                .get(2)
                .map(std::path::PathBuf::from)
                .or_else(|| {
                    std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
                })
                .ok_or("Cannot determine installation")?;
            input::configure(&sys, arg(1)?, &directory)
        }
        _ => Err("Unknown TV helper command".into()),
    }
}
fn main() {
    match run() {
        Ok(reply) => println!("{reply}"),
        Err(error) => {
            eprintln!("Luma TV helper: {error}");
            std::process::exit(1);
        }
    }
}
