//! The shells the integrated terminal can run: the ones found on this computer. The window only ever
//! names one by its id, never a program or its arguments.

use std::path::PathBuf;

/// How the terminal learns that a command is running in a shell.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Busy {
    /// The shell reports each command's start (OSC 633;C) and the next prompt (633;D).
    Marks,
    /// Only the next prompt is reported: a command starts with Enter.
    Enter,
    /// Asked of the system: which program has the terminal (macOS, Linux).
    Foreground,
}

pub struct Shell {
    pub id: &'static str,
    pub name: &'static str,
    pub file: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub busy: Busy,
}

/// The shells that can also be opened as administrator.
pub const ADMIN: &[&str] = &["powershell", "cmd"];

/// PowerShell reports each command's start and the next prompt.
#[cfg(windows)]
const PS_INTEGRATION: &str = "$global:__gbP=$function:prompt; function global:prompt { [char]27+']633;D'+[char]7+(& $global:__gbP) }; if (Get-Module PSReadLine) { Set-PSReadLineKeyHandler -Chord Enter -ScriptBlock { [Console]::Write([char]27+']633;C'+[char]7); [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine() } }";

/// Bash does the same. Set from its own prompt hook, so a profile that replaces the hook turns both off.
#[cfg(windows)]
const BASH_INTEGRATION: &str =
    r"export -n PROMPT_COMMAND; PS0='\e]633;C\a'; printf '\033]633;D\007'";

#[cfg(windows)]
pub fn system32() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(root).join("System32")
}

#[cfg(windows)]
pub fn powershell_exe() -> PathBuf {
    system32().join("WindowsPowerShell\\v1.0\\powershell.exe")
}

/// `<Git>\bin\bash.exe` of the Git this app uses. Never "bash" from the PATH: on Windows that is
/// usually the one of the Linux subsystem.
#[cfg(windows)]
async fn git_bash() -> Option<PathBuf> {
    let at =
        crate::git::runner::run_git(&std::env::temp_dir(), &["--exec-path"], Default::default())
            .await
            .ok()?;
    std::path::Path::new(at.trim())
        .ancestors()
        .find(|d| d.join("git-bash.exe").is_file())
        .map(|d| d.join("bin").join("bash.exe"))
        .filter(|f| f.is_file())
}

/// Every shell of this computer, the default one first.
#[cfg(windows)]
pub async fn installed() -> Vec<Shell> {
    let mut out = Vec::new();
    let ps = powershell_exe();
    out.push(Shell {
        id: "powershell",
        name: "PowerShell",
        file: if ps.is_file() {
            ps
        } else {
            "powershell.exe".into()
        },
        args: [
            "-NoLogo",
            "-NoExit",
            "-ExecutionPolicy",
            "RemoteSigned",
            "-Command",
            PS_INTEGRATION,
        ]
        .map(String::from)
        .to_vec(),
        env: vec![],
        busy: Busy::Marks,
    });
    let cmd = system32().join("cmd.exe");
    if cmd.is_file() {
        let prompt = std::env::var("PROMPT").unwrap_or_else(|_| "$P$G".into());
        out.push(Shell {
            id: "cmd",
            name: "Command Prompt",
            file: cmd,
            args: vec![],
            env: vec![("PROMPT".into(), format!("$E]633;D$E\\{prompt}"))],
            busy: Busy::Enter,
        });
    }
    if let Some(file) = git_bash().await {
        out.push(Shell {
            id: "git-bash",
            name: "Git Bash",
            file,
            args: vec!["--login".into(), "-i".into()],
            env: vec![
                ("CHERE_INVOKING".into(), "1".into()),
                ("PROMPT_COMMAND".into(), BASH_INTEGRATION.into()),
            ],
            busy: Busy::Marks,
        });
    }
    out
}

/// The login shell first, then the other well-known ones of /etc/shells.
#[cfg(not(windows))]
pub async fn installed() -> Vec<Shell> {
    let fallback = if cfg!(target_os = "macos") {
        "/bin/zsh"
    } else {
        "/bin/bash"
    };
    let login = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.into());
    let listed = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    unix_shells(&login, &listed, |p| p.is_file())
}

#[cfg(any(not(windows), test))]
fn unix_shells(login: &str, listed: &str, exists: impl Fn(&std::path::Path) -> bool) -> Vec<Shell> {
    const KNOWN: &[&str] = &["zsh", "bash", "fish"];
    let mut out: Vec<Shell> = Vec::new();
    let others = listed.lines().map(str::trim).filter(|l| l.starts_with('/'));
    for (i, line) in std::iter::once(login).chain(others).enumerate() {
        let file = PathBuf::from(line);
        let base = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let name = match KNOWN.iter().find(|k| **k == base) {
            Some(k) => *k,
            None if i == 0 => "shell",
            None => continue,
        };
        if out.iter().any(|s| s.name == name) || (i > 0 && !exists(&file)) {
            continue;
        }
        out.push(Shell {
            id: name,
            name,
            file,
            args: vec!["-l".into()],
            env: vec![],
            busy: Busy::Foreground,
        });
    }
    out
}

/// The program and its arguments for a window of its own that starts in `dir`. A shell started as
/// administrator begins in the system folder, so it goes to `dir` itself. A folder may be named
/// anything (`a & b`, `it’s`, `100%PATH%`), and none of that may run as administrator.
#[cfg(windows)]
pub fn own_window(id: &str, dir: &str) -> Option<(PathBuf, String)> {
    use base64::Engine;
    let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    if dir.chars().any(|c| c == '"' || c.is_control()) {
        return None;
    }
    match id {
        "powershell" => {
            let go = format!(
                "Set-Location -LiteralPath ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{}')))",
                b64(dir.as_bytes())
            );
            let utf16: Vec<u8> = go.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let args = format!("-NoLogo -NoExit -EncodedCommand {}", b64(&utf16));
            Some((powershell_exe(), args))
        }
        "cmd" => {
            // Quotes keep everything but %NAME%. Outside quotes a ^ keeps that too: it becomes a part of the
            // variable's name, which then doesn't exist.
            let to = if dir.contains('%') {
                dir.chars()
                    .flat_map(|c| (!c.is_alphanumeric()).then_some('^').into_iter().chain([c]))
                    .collect()
            } else {
                format!("\"{dir}\"")
            };
            Some((system32().join("cmd.exe"), format!("/K cd /d {to}")))
        }
        _ => None,
    }
}

/// Opens a program as administrator, after Windows asked for permission. False: the person said no.
#[cfg(windows)]
pub fn run_as_admin(owner: isize, file: &std::path::Path, args: &str) -> std::io::Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }
    const SHOW_NORMAL: i32 = 1;
    const CANCELLED: i32 = 1223;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, file, args) = (
        wide("runas".as_ref()),
        wide(file.as_os_str()),
        wide(args.as_ref()),
    );
    // SAFETY: every string is alive during the call and ends with a zero; a null folder means "none given".
    let answer = unsafe {
        ShellExecuteW(
            owner,
            verb.as_ptr(),
            file.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SHOW_NORMAL,
        )
    };
    if answer > 32 {
        return Ok(true);
    }
    let e = std::io::Error::last_os_error();
    if e.raw_os_error() == Some(CANCELLED) {
        Ok(false)
    } else {
        Err(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_lists_the_login_shell_first_and_each_once() {
        let listed = "# shells\n/bin/bash\n/bin/sh\n/bin/zsh\n/usr/bin/zsh\n/opt/fish\n";
        let ids = |login: &str| -> Vec<&str> {
            unix_shells(login, listed, |p| p != std::path::Path::new("/opt/fish"))
                .iter()
                .map(|s| s.id)
                .collect()
        };
        assert_eq!(ids("/bin/zsh"), ["zsh", "bash"]);
        assert_eq!(ids("/opt/homebrew/bin/fish"), ["fish", "bash", "zsh"]);
        assert_eq!(ids("/bin/tcsh"), ["shell", "bash", "zsh"]);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_lists_only_what_is_there() {
        let all = installed().await;
        assert_eq!(all[0].id, "powershell");
        for s in &all {
            assert!(s.file.is_file(), "{:?}", s.file);
            let low = s.file.display().to_string().to_lowercase();
            assert!(!low.contains("windowsapps") && !low.ends_with("system32\\bash.exe"));
        }
    }

    /// Runs the very command line in a real, not elevated shell. Answers where it ended up, and what it said.
    #[cfg(windows)]
    fn run_there(id: &str, dir: &str, mark: &std::path::Path) -> (String, String) {
        use base64::Engine;
        use std::os::windows::process::CommandExt;
        let (file, args) = own_window(id, dir).unwrap();
        // The same line, but it writes down where it is, and ends.
        let args = if id == "cmd" {
            format!("{} & cd > \"%GB_MARK%\"", args.replacen("/K", "/U /C", 1))
        } else {
            let e = base64::engine::general_purpose::STANDARD;
            let mut script = e.decode(args.rsplit(' ').next().unwrap()).unwrap();
            let add = "; [IO.File]::WriteAllText($env:GB_MARK, (Get-Location).ProviderPath, [Text.Encoding]::Unicode)";
            script.extend(add.encode_utf16().flat_map(u16::to_le_bytes));
            format!("-NoProfile -EncodedCommand {}", e.encode(script))
        };
        let out = std::process::Command::new(file)
            .raw_arg(&args)
            .env("GB_MARK", mark)
            .creation_flags(0x0800_0000)
            .output()
            .unwrap();
        let units: Vec<u16> = std::fs::read(mark)
            .unwrap_or_default()
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        let got = String::from_utf16_lossy(&units);
        (
            got.trim_start_matches('\u{feff}').trim_end().to_string(),
            String::from_utf8_lossy(&out.stdout).replace('\0', ""),
        )
    }

    /// Names made to break out of the command line.
    #[cfg(windows)]
    #[test]
    fn own_window_starts_in_any_folder_and_runs_nothing_else() {
        let base = std::env::temp_dir().join(format!("gb-shells-{}", std::process::id()));
        let names = [
            "plain",
            "two words",
            "a & echo OWNED & b",
            "it's; echo OWNED",
            "it\u{2019}; echo OWNED; \u{2019}",
            "100%PATH% ^& echo OWNED",
            "%OS%",
            "a^b (c) !d! $(echo OWNED) `x`, =e;",
            "বাবা",
        ];
        std::thread::scope(|s| {
            for id in ADMIN {
                for (i, name) in names.iter().enumerate() {
                    let base = &base;
                    s.spawn(move || {
                        let dir = base.join(name);
                        std::fs::create_dir_all(&dir).unwrap();
                        let want = dir.display().to_string();
                        let (got, said) =
                            run_there(id, &want, &base.join(format!("where-{id}-{i}.txt")));
                        assert_eq!(got, want, "{id}");
                        assert!(
                            !said.contains("OWNED"),
                            "{id} ran the folder's name: {said}"
                        );
                    });
                }
            }
        });
        std::fs::remove_dir_all(&base).unwrap();
        assert!(own_window("cmd", "C:\\a\" & calc").is_none());
        assert!(own_window("git-bash", "C:\\a").is_none());
    }
}
