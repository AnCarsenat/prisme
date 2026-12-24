//! A minimal reader for flattened device trees (`.dtb`, devicetree specification v0.4,
//! chapter 5): enough to walk the nodes and read their properties. No dependency, no `dtc`.

use std::fmt;

/// One node: its name (`unit@addr`), its properties in order, its children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// The node name, empty for the root.
    pub name: String,
    /// `(name, value)` pairs, values as raw bytes.
    pub props: Vec<(String, Vec<u8>)>,
    /// Child nodes.
    pub children: Vec<Node>,
}

/// Why a blob is not a device tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a valid device tree blob: {}", self.0)
    }
}

const MAGIC: u32 = 0xd00d_feed;
const BEGIN_NODE: u32 = 1;
const END_NODE: u32 = 2;
const PROP: u32 = 3;
const NOP: u32 = 4;
const END: u32 = 9;

fn be32(b: &[u8], at: usize) -> Result<u32, Error> {
    b.get(at..at + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| Error(format!("truncated at offset {at:#x}")))
}

fn cstr(b: &[u8], at: usize) -> Result<(String, usize), Error> {
    let rest = b.get(at..).ok_or_else(|| Error(format!("string offset {at:#x} out of range")))?;
    let len = rest.iter().position(|&c| c == 0).ok_or_else(|| Error(format!("unterminated string at {at:#x}")))?;
    Ok((String::from_utf8_lossy(&rest[..len]).into_owned(), len))
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

/// Parse a device tree blob into its root node.
pub fn parse(blob: &[u8]) -> Result<Node, Error> {
    if be32(blob, 0)? != MAGIC {
        return Err(Error("bad magic".into()));
    }
    let total = be32(blob, 4)? as usize;
    if total > blob.len() {
        return Err(Error(format!("header says {total} bytes, file has {}", blob.len())));
    }
    let blob = &blob[..total];
    let off_struct = be32(blob, 8)? as usize;
    let off_strings = be32(blob, 12)? as usize;
    let version = be32(blob, 20)?;
    if version < 16 {
        return Err(Error(format!("version {version} is older than 16")));
    }
    let mut pos = off_struct;
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;
    loop {
        let token = be32(blob, pos)?;
        pos += 4;
        match token {
            BEGIN_NODE => {
                let (name, len) = cstr(blob, pos)?;
                pos = align4(pos + len + 1);
                stack.push(Node { name, props: Vec::new(), children: Vec::new() });
            }
            END_NODE => {
                let node = stack.pop().ok_or_else(|| Error("unbalanced END_NODE".into()))?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None if root.is_none() => root = Some(node),
                    None => return Err(Error("two root nodes".into())),
                }
            }
            PROP => {
                let len = be32(blob, pos)? as usize;
                let nameoff = be32(blob, pos + 4)? as usize;
                pos += 8;
                let value = blob
                    .get(pos..pos + len)
                    .ok_or_else(|| Error(format!("property value at {pos:#x} truncated")))?
                    .to_vec();
                pos = align4(pos + len);
                let (name, _) = cstr(blob, off_strings + nameoff)?;
                stack.last_mut().ok_or_else(|| Error("property outside a node".into()))?.props.push((name, value));
            }
            NOP => {}
            END => break,
            t => return Err(Error(format!("unknown token {t:#x} at {:#x}", pos - 4))),
        }
    }
    if !stack.is_empty() {
        return Err(Error("unterminated node".into()));
    }
    root.ok_or_else(|| Error("no root node".into()))
}

impl Node {
    /// A property's raw value.
    pub fn prop(&self, name: &str) -> Option<&[u8]> {
        self.props.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_slice())
    }

    /// A string-list property (`compatible`), split at the NULs.
    pub fn strings(&self, name: &str) -> Vec<String> {
        self.prop(name)
            .map(|v| {
                v.split(|&c| c == 0)
                    .filter(|s| !s.is_empty())
                    .map(|s| String::from_utf8_lossy(s).into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The node's own `status`: true unless it says something other than "okay"/"ok"
    /// (no `status` means enabled, devicetree specification §2.3.4).
    pub fn own_status_okay(&self) -> bool {
        match self.strings("status").first() {
            None => true,
            Some(s) => s == "okay" || s == "ok",
        }
    }

    /// Visit every node with its path and whether it is enabled: its own status and every
    /// ancestor's are okay.
    pub fn walk<F: FnMut(&str, &Node, bool)>(&self, f: &mut F) {
        fn go<F: FnMut(&str, &Node, bool)>(n: &Node, path: &str, parent_ok: bool, f: &mut F) {
            let ok = parent_ok && n.own_status_okay();
            f(path, n, ok);
            for c in &n.children {
                let p = if path == "/" { format!("/{}", c.name) } else { format!("{path}/{}", c.name) };
                go(c, &p, ok, f);
            }
        }
        go(self, "/", true, f);
    }
}
