use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    Claude,
    Chatgpt,
}

fn write_json(path: PathBuf, value: Value) -> io::Result<()> {
    fs::write(path, serde_json::to_vec_pretty(&value)?)
}

pub(super) fn prepare(client: Client, root: &Path, socket: &Path) -> io::Result<PathBuf> {
    match client {
        Client::Claude => {
            let dir = root.join("extension");
            fs::create_dir_all(&dir)?;
            fs::write(
                dir.join("connect"),
                "#!/bin/sh\nexec /usr/bin/nc -U \"$1\"\n",
            )?;
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.join("connect"), fs::Permissions::from_mode(0o700))?;
            write_json(
                dir.join("manifest.json"),
                json!({
                    "manifest_version":"0.3","name":"coplayer","version":env!("CARGO_PKG_VERSION"),
                    "description":"Read local campaigns and propose memory updates from saved captures.","author":{"name":"Coplayer"},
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
        Client::Chatgpt => {
            let catalog = root.join("catalog");
            let plugin = catalog.join("plugins/coplayer");
            let index = catalog.join(".agents/plugins");
            fs::create_dir_all(&plugin)?;
            fs::create_dir_all(&index)?;
            write_json(
                plugin.join("plugin.json"),
                json!({
                    "$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json",
                    "name":"coplayer","version":env!("CARGO_PKG_VERSION"),"description":"Read local campaigns and propose memory updates from saved captures."
                }),
            )?;
            write_json(
                plugin.join("mcp.json"),
                json!({
                    "$schema":"https://agent-plugins.org/schemas/1.0.0/mcp.schema.json",
                    "mcpServers":{"coplayer":{"type":"stdio","command":"/usr/bin/nc","args":["-U",socket]}}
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
    }
}
