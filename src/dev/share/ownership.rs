//! Check the exact accepted loopback connection before sending any HTTP request.
//! A listening port by itself could belong to an emulator, inspector or another user.
use std::{collections::BTreeSet, fs, net::Ipv4Addr, time::Duration};

use anyhow::{Context, Result, bail};
use tokio::net::TcpStream;

pub(super) async fn connect(pid: u32, port: u16) -> Result<TcpStream> {
    let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
    let local = socket.local_addr()?.port();
    // An established socket gets its userspace inode when accept(2) returns.
    for _ in 0..10 {
        if tokio::task::spawn_blocking(move || owned(pid, port, local)).await?? {
            return Ok(socket);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    bail!("requested port is not owned by the dev command")
}

fn connection_inode(table: &str, port: u16, local: u16) -> Option<u64> {
    let ipv4 = u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets());
    let ipv6_prefix = u32::from_ne_bytes([0, 0, 255, 255]);
    let loopback = format!("{ipv4:08X}");
    let mapped = format!("0000000000000000{ipv6_prefix:08X}{loopback}");
    let host = [
        format!("{loopback}:{port:04X}"),
        format!("{mapped}:{port:04X}"),
    ];
    let guest = [
        format!("{loopback}:{local:04X}"),
        format!("{mapped}:{local:04X}"),
    ];
    table.lines().find_map(|line| {
        let mut row = line.split_whitespace().skip(1);
        let source = row.next()?;
        let dest = row.next()?;
        if row.next()? != "01"
            || !host.iter().any(|a| a == source)
            || !guest.iter().any(|a| a == dest)
        {
            return None;
        }
        row.nth(5)?.parse::<u64>().ok().filter(|n| *n != 0)
    })
}

fn owned(root: u32, port: u16, local: u16) -> Result<bool> {
    let Some(inode) = ["tcp", "tcp6"].iter().find_map(|name| {
        let table = fs::read_to_string(format!("/proc/self/net/{name}")).ok()?;
        connection_inode(&table, port, local)
    }) else {
        return Ok(false);
    };
    let target = format!("socket:[{inode}]");
    let mut pids = vec![root];
    let mut visited = BTreeSet::new();
    while let Some(pid) = pids.pop() {
        if !visited.insert(pid) {
            continue;
        }
        if visited.len() > 256 {
            bail!("dev process tree too large")
        }
        let path = format!("/proc/{pid}");
        if fs::read_dir(format!("{path}/fd"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|fd| {
                fs::read_link(fd.path()).is_ok_and(|link| link.as_os_str() == target.as_str())
            })
        {
            return Ok(true);
        }
        for task in fs::read_dir(format!("{path}/task"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if let Ok(children) = fs::read_to_string(task.path().join("children")) {
                for child in children.split_whitespace() {
                    pids.push(child.parse::<u32>().context("invalid child pid")?);
                }
            }
        }
    }
    Ok(false)
}
