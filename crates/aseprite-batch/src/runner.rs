//! Aseprite solo recibe nombres internos en una carpeta temporal exclusiva.
use crate::{Result, paths::read};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const LIMIT: u64 = 65536;
const DONE: &str = "MCP_SCRIPT_OK";

fn binary() -> Result<PathBuf> {
    let name = env::var_os("ASEPRITE_PATH")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("aseprite{}", env::consts::EXE_SUFFIX).into());
    let path = Path::new(&name);
    if path.components().count() > 1 && path.is_file() {
        return Ok(path.canonicalize()?);
    }
    if path.components().count() == 1 {
        for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
            if !dir.as_os_str().is_empty() && dir.join(path).is_file() {
                return Ok(dir.join(path).canonicalize()?);
            }
        }
    }
    Err("No se encontró Aseprite. Comprueba ASEPRITE_PATH o PATH".into())
}

fn timeout(raw: &str) -> Duration {
    raw.trim()
        .parse()
        .ok()
        .and_then(|n| Duration::try_from_secs_f64(n).ok())
        .filter(|n| !n.is_zero())
        .unwrap_or(Duration::from_secs(60))
}

fn drain(pipe: impl Read + Send + 'static) -> thread::JoinHandle<std::io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut buf = vec![];
        pipe.take(LIMIT + 1).read_to_end(&mut buf)?;
        Ok(buf)
    })
}

fn spawn(cmd: &mut Command, limit: Duration) -> Result<(bool, Vec<u8>, Vec<u8>)> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo iniciar Aseprite: {e}"))?;
    let out = drain(child.stdout.take().unwrap());
    let err = drain(child.stderr.take().unwrap());
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if out.is_finished() && err.is_finished() => {
                let output = out.join().map_err(|_| "Falló la lectura de stdout")??;
                let errors = err.join().map_err(|_| "Falló la lectura de stderr")??;
                return Ok((status.success(), output, errors));
            }
            Ok(_) if start.elapsed() < limit => thread::sleep(Duration::from_millis(5)),
            result => {
                let _ = child.kill();
                child.wait()?;
                result?;
                return Err(format!("Aseprite excedió el tiempo límite de {limit:?}").into());
            }
        }
    }
}

pub fn quote(value: &str) -> String {
    use std::fmt::Write;
    let mut s = String::from("\"");
    for c in value.chars() {
        match c {
            '\\' | '"' => {
                s.push('\\');
                s.push(c);
            }
            '\0'..='\x1f' | '\x7f' => write!(s, "\\{:03}", c as u32).unwrap(),
            _ => s.push(c),
        }
    }
    s.push('"');
    s
}

pub fn execute(dir: &Path, input: Option<&[u8]>, body: &str) -> Result<(Vec<u8>, String)> {
    execute_with_asset(dir, input, body, None)
}

pub fn execute_with_asset(
    dir: &Path,
    input: Option<&[u8]>,
    body: &str,
    asset: Option<&[u8]>,
) -> Result<(Vec<u8>, String)> {
    let limit = timeout(&env::var("ASEPRITE_TIMEOUT_SECONDS").unwrap_or_default());
    run(dir, input, body, asset, Command::new(binary()?), |cmd| {
        spawn(cmd, limit)
    })
}

fn run(
    dir: &Path,
    input: Option<&[u8]>,
    body: &str,
    asset: Option<&[u8]>,
    mut cmd: Command,
    start: impl FnOnce(&mut Command) -> Result<(bool, Vec<u8>, Vec<u8>)>,
) -> Result<(Vec<u8>, String)> {
    let tmp = tempfile::tempdir_in(dir)?;
    if let Some(asset) = asset {
        fs::write(tmp.path().join("asset.aseprite"), asset)?;
    }
    cmd.current_dir(tmp.path()).arg("--batch");
    if let Some(data) = input {
        fs::write(tmp.path().join("input.aseprite"), data)?;
        cmd.arg("input.aseprite");
    }
    let script = format!(
        r#"local spr = app.activeSprite
local function edit()
{body}
end
local ok, reason = pcall(function()
edit()
assert(spr and spr == app.activeSprite, "Sprite activo inválido")
spr:saveAs("output.aseprite")
end)
if ok then print("{DONE}") else print("ERROR:" .. tostring(reason)) end
"#
    );
    fs::write(tmp.path().join("edit.lua"), script)?;
    let (ok, out, err) = start(cmd.args(["--script", "edit.lua"]))?;
    if out.len() as u64 > LIMIT || err.len() as u64 > LIMIT {
        return Err("Salida truncada de Aseprite. Superó 65536 bytes por canal".into());
    }
    let out = String::from_utf8_lossy(&out);
    let err = String::from_utf8_lossy(&err);
    if let Some(line) = out
        .lines()
        .chain(err.lines())
        .find(|line| line.trim_start().starts_with("ERROR:"))
    {
        return Err(line.chars().take(2000).collect::<String>().into());
    }
    if !ok || !out.lines().any(|line| line.trim() == DONE) {
        return Err(format!(
            "Aseprite no confirmó el script. {}",
            format!("{err} {out}")
                .chars()
                .take(2000)
                .collect::<String>()
        )
        .into());
    }
    let bytes = read(&tmp.path().join("output.aseprite"), 256 * 1024 * 1024)?
        .ok_or("Aseprite no produjo el sprite de salida")?;
    Ok((
        bytes,
        out.lines()
            .filter(|line| line.trim() != DONE)
            .collect::<Vec<_>>()
            .join("\n"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulated_process() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (data, output) = run(
            dir.path(),
            Some(b"antes"),
            "local x = 1",
            None,
            Command::new("simulado"),
            |cmd| {
                assert_eq!(
                    cmd.get_args().collect::<Vec<_>>(),
                    ["--batch", "input.aseprite", "--script", "edit.lua"]
                );
                let path = cmd.get_current_dir().unwrap();
                assert_eq!(fs::read(path.join("input.aseprite"))?, b"antes");
                assert!(fs::read_to_string(path.join("edit.lua"))?.contains("local x = 1"));
                fs::write(path.join("output.aseprite"), "después".as_bytes())?;
                Ok((true, format!("aviso\n{DONE}\n").into_bytes(), vec![]))
            },
        )?;
        assert_eq!(data, "después".as_bytes());
        assert_eq!(output, "aviso");
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        assert_eq!(quote("ñ\"\\\n\x002"), r#""ñ\"\\\010\0002""#);
        Ok(())
    }

    #[test]
    fn simulated_failures() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for (ok, out, err, expected) in [
            (true, "ERROR:test\nMCP_SCRIPT_OK", "", "ERROR:test"),
            (true, DONE, " ERROR:otro", "ERROR:otro"),
            (false, DONE, "fallo", "fallo"),
            (true, "", "", "confirmó"),
            (true, DONE, "", "no produjo"),
            (true, &"x".repeat(65537), "", "truncada"),
        ] {
            let failure = run(dir.path(), None, "", None, Command::new("simulado"), |_| {
                Ok((ok, out.into(), err.into()))
            })
            .unwrap_err();
            assert!(failure.to_string().contains(expected), "{failure}");
        }
        Ok(())
    }

    #[test]
    fn process_timeout() -> Result<()> {
        assert_eq!(timeout("nan"), Duration::from_secs(60));
        assert_eq!(timeout("0"), Duration::from_secs(60));
        let mut cmd = Command::new(env::current_exe()?);
        cmd.args(["--exact", "runner::tests::process_timeout"]);
        if env::var_os("MCP_TEST_SLEEP").is_some() {
            thread::sleep(Duration::from_secs(10));
            return Ok(());
        }
        cmd.env("MCP_TEST_SLEEP", "1");
        assert!(
            spawn(&mut cmd, timeout("0.05"))
                .unwrap_err()
                .to_string()
                .contains("tiempo límite")
        );
        Ok(())
    }
}
