//! Runtime declarations in a checked npm package.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpmManifest {
    pub name: Option<String>,
    pub valid: bool,
    pub runtime: BTreeSet<String>,
    pub development: BTreeSet<String>,
}

impl NpmManifest {
    pub fn from_json(package: &Value) -> Self {
        let names = |key: &str| {
            package
                .get(key)
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|entries| entries.keys().cloned())
        };
        Self {
            name: package["name"].as_str().map(String::from),
            valid: package.is_object(),
            runtime: ["dependencies", "peerDependencies", "optionalDependencies"]
                .into_iter()
                .flat_map(names)
                .collect(),
            development: names("devDependencies").collect(),
        }
    }
}

/// Strip the subpath while retaining both parts of a scoped package name.
pub fn npm_package_name(specifier: &str) -> Option<&str> {
    if specifier.is_empty()
        || specifier.starts_with(['.', '/', '#', '$'])
        || specifier.contains(':')
        || BUILTINS.contains(&specifier)
    {
        return None;
    }
    let scoped = specifier.starts_with('@');
    if scoped && !specifier.contains('/') {
        return None;
    }
    let end = specifier
        .match_indices('/')
        .nth(usize::from(scoped))
        .map_or(specifier.len(), |(at, _)| at);
    Some(&specifier[..end])
}

// Node built-ins that can be imported without the node: prefix.
const BUILTINS: &[&str] = &[
    "_http_agent",
    "_http_client",
    "_http_common",
    "_http_incoming",
    "_http_outgoing",
    "_http_server",
    "_stream_duplex",
    "_stream_passthrough",
    "_stream_readable",
    "_stream_transform",
    "_stream_wrap",
    "_stream_writable",
    "_tls_common",
    "_tls_wrap",
    "assert",
    "assert/strict",
    "async_hooks",
    "buffer",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "dns/promises",
    "domain",
    "events",
    "fs",
    "fs/promises",
    "http",
    "http2",
    "https",
    "inspector",
    "inspector/promises",
    "module",
    "net",
    "os",
    "path",
    "path/posix",
    "path/win32",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "readline/promises",
    "repl",
    "stream",
    "stream/consumers",
    "stream/promises",
    "stream/web",
    "string_decoder",
    "sys",
    "timers",
    "timers/promises",
    "tls",
    "trace_events",
    "tty",
    "url",
    "util",
    "util/types",
    "v8",
    "vm",
    "wasi",
    "worker_threads",
    "zlib",
];
