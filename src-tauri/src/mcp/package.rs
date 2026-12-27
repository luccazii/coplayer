use super::Stdio;
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

fn write_json(path: PathBuf, value: Value) -> io::Result<()> {
    fs::write(path, serde_json::to_vec_pretty(&value)?)
}

/// Claude Desktop extension that bridges stdio to the Unix socket with the system `nc`.
#[cfg(target_os = "macos")]
pub(super) fn extension(root: &Path, socket: &Path) -> io::Result<PathBuf> {
    use std::{os::unix::fs::PermissionsExt, process::Command};

    let dir = root.join("extension");
    fs::create_dir_all(&dir)?;
    fs::write(
        dir.join("connect"),
        "#!/bin/sh\nexec /usr/bin/nc -U \"$1\"\n",
    )?;
    fs::set_permissions(dir.join("connect"), fs::Permissions::from_mode(0o700))?;
    write_json(
        dir.join("manifest.json"),
        json!({
            "manifest_version":"0.3","name":"coplayer","version":env!("CARGO_PKG_VERSION"),
            "description":"Read local campaigns, capture an authorized game window on request and propose memory updates.","author":{"name":"Coplayer"},
            "compatibility":{"platforms":["darwin"]},
            "server":{"type":"binary","entry_point":"connect","mcp_config":{
                "command":"${__dirname}/connect","args":[socket]}}
        }),
    )?;

    let package = root.join("Coplayer.mcpb");
    let status = Command::new("/usr/bin/zip")
        .current_dir(&dir)
        .arg("-q")
        .arg(&package)
        .args(["manifest.json", "connect"])
        .status()?;
    if !status.success() {
        return Err(io::Error::other("Failed to package Claude extension"));
    }

    Ok(package)
}

/// Local ChatGPT plugin catalog that launches the platform stdio command.
pub(super) fn catalog(root: &Path, stdio: &Stdio) -> io::Result<PathBuf> {
    let catalog = root.join("catalog");
    let plugin = catalog.join("plugins/coplayer");
    let index = catalog.join(".agents/plugins");
    fs::create_dir_all(&plugin)?;
    fs::create_dir_all(&index)?;

    write_json(
        plugin.join("plugin.json"),
        json!({
            "$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json",
            "name":"coplayer","version":env!("CARGO_PKG_VERSION"),"description":"Read local campaigns, capture an authorized game window on request and propose memory updates."
        }),
    )?;
    write_json(
        plugin.join("mcp.json"),
        json!({
            "$schema":"https://agent-plugins.org/schemas/1.0.0/mcp.schema.json",
            "mcpServers":{"coplayer":{"type":"stdio","command":stdio.command,"args":stdio.args}}
        }),
    )?;
    write_json(
        index.join("marketplace.json"),
        json!({
            "name":"coplayer-local","interface":{"displayName":"Coplayer"},
            "plugins":[{"name":"coplayer","source":{"source":"local","path":"./plugins/coplayer"},
                "policy":{"installation":"AVAILABLE","authentication":"ON_INSTALL"},"category":"Productivity"}]
        }),
    )?;

    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_launches_the_platform_stdio_command() {
        let directory = tempfile::tempdir().unwrap();
        let stdio = Stdio {
            command: PathBuf::from("coplayer-bridge"),
            args: vec!["--endpoint".into(), "local".into()],
        };

        let catalog = catalog(directory.path(), &stdio).unwrap();

        let config: Value =
            serde_json::from_slice(&fs::read(catalog.join("plugins/coplayer/mcp.json")).unwrap())
                .unwrap();
        let server = &config["mcpServers"]["coplayer"];
        assert_eq!(server["type"], "stdio");
        assert_eq!(server["command"], "coplayer-bridge");
        assert_eq!(server["args"], json!(["--endpoint", "local"]));
        assert!(catalog.join(".agents/plugins/marketplace.json").is_file());
    }
}
