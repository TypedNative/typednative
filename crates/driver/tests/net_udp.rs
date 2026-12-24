mod network_profiles;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.net;
import std.time;
import core.cancellation;
import alloc.array;
function buffer(n: usize): alloc.array.Array<u8> {
    let b = alloc.array.Array<u8>.new(); let i: usize = 0;
    while (i < n) { b.push(7); i = i + 1; } return b;
}
async function async_dial(read auth: std.net.NetAuthority, read candidates: Slice<std.net.SocketAddr>, port: u16): void {
    let deadline = std.time.Deadline.after(std.time.Duration(2000000000));
    { let unused = auth.connect_happy_async_until(candidates, deadline); }
    let stream = try await auth.connect_happy_async_until(candidates, deadline) else { return; };
    let endpoint = try stream.peer_addr() else { return; };
    println(endpoint.port == port);
    let closed = try stream.close() else { return; };
    let named = try await auth.connect_host_happy_async_until("localhost", port, deadline) else { return; };
    let peer = try named.peer_addr() else { return; };
    println(peer.port == port);
    let closed_named = try named.close() else { return; };
    let stop = core.cancellation.CancelToken.signaled(); stop.cancel();
    match (await auth.connect_happy_async_cancellable(candidates, stop, deadline)) {
        Err(.Cancelled) => { println("async-cancelled"); }, _ => {}
    }
}
function main(ctx: std.context.ProcessContext): void {
    match (ctx.net.open_raw(std.net.SocketAddr.loopback_v4(0), 0)) {
        Err(.InvalidInput) => { println("raw-protocol"); }, _ => {}
    }
    match (ctx.net.open_raw(std.net.SocketAddr.loopback_v4(80), 253)) {
        Err(.InvalidInput) => { println("raw-port"); }, _ => {}
    }
    let raw_rules = std.net.NetRestrictions.new();
    let restricted_raw = try ctx.net.restrict(raw_rules) else { return; };
    match (restricted_raw.open_raw(std.net.SocketAddr.loopback_v4(0), 253)) {
        Err(.PermissionDenied) => { println("raw-denied"); }, _ => {}
    }
    match (ctx.net.open_raw(std.net.SocketAddr.loopback_v4(0), 253)) {
        Ok(raw) => { let endpoint = try raw.local_addr() else { return; }; println(endpoint.port == 0); },
        Err(.PermissionDenied) => { println(true); }, Err(.Unsupported) => { println(true); }, _ => {}
    }
    let a = try ctx.net.udp_bind(std.net.SocketAddr.loopback_v4(0)) else { println("bind-a"); return; };
    let b = try ctx.net.udp_bind(std.net.SocketAddr.loopback_v4(0)) else { println("bind-b"); return; };
    let ttl = try a.set_unicast_hops(std.net.IpFamily.V4, 37) else { return; };
    println((try a.unicast_hops(std.net.IpFamily.V4) else { return; }) == 37);
    match (a.set_unicast_hops(std.net.IpFamily.V4, 0)) { Err(.InvalidInput) => { println("invalid-hops"); }, _ => {} }
    match (a.set_traffic_class(std.net.IpFamily.V4, 40)) {
        Ok(_) => { println((try a.traffic_class(std.net.IpFamily.V4) else { return; }) == 40); },
        Err(.Unsupported) => { println(true); },
        _ => { println(false); },
    }
    let on = try a.set_broadcast(true) else { return; };
    println(try a.broadcast() else { return; });
    let off = try a.set_broadcast(false) else { return; };
    println(try a.broadcast() else { return; });
    let send = try a.set_send_buffer_size(16384) else { return; };
    let recv = try b.set_receive_buffer_size(16384) else { return; };
    println((try a.send_buffer_size() else { return; }) > 0);
    println((try b.receive_buffer_size() else { return; }) > 0);
    match (a.set_send_buffer_size(0)) { Err(.InvalidInput) => { println("invalid-size"); }, _ => {} }
    let aa = try a.local_addr() else { return; }; let ba = try b.local_addr() else { return; };
    let group = std.net.SocketAddr.v4(239, 255, 42, 17, aa.port);
    let iface = std.net.MulticastInterface.V4(127, 0, 0, 1);
    let bound = try ctx.net.udp_bind(std.net.SocketAddr.any_v4(0)) else { return; };
    let endpoint = try bound.local_addr() else { return; };
    let multicast = std.net.SocketAddr.v4(239, 255, 42, 17, endpoint.port);
    let membership = try bound.join_multicast(multicast, iface) else { println("join-failed"); return; };
    let default_iface = try a.multicast_interface() else { return; };
    println(match (default_iface) { .Default => true, else => false, });
    let muted = try a.set_multicast_loop(false) else { return; };
    println(!(try a.multicast_loop() else { return; }));
    let loopback = try a.set_multicast_loop(true) else { return; };
    println(try a.multicast_loop() else { return; });
    let hops = try a.set_multicast_hops(17) else { return; };
    println((try a.multicast_hops() else { return; }) == 17);
    let outbound = try a.set_multicast_interface(iface) else { return; };
    let selected = try a.multicast_interface() else { return; };
    println(match (selected) {
        .V4Address(a, b, c, d) => a == 127 && b == 0 && c == 0 && d == 1,
        .InterfaceIndex(index) => index > 0,
        else => false,
    });
    let m_sent = try a.send_to(buffer(1).slice(), multicast) else { println("multicast-send-failed"); return; };
    let write m_buffer = buffer(2);
    let datagram = try bound.recv_from_until(write m_buffer.slice_mut(), std.time.Deadline.after(std.time.Duration(1000000000))) else { println("multicast-recv-failed"); return; };
    println(datagram.len == 1 && m_buffer.slice()[0] == 7);
    let departed = try bound.leave_multicast(multicast, iface) else { return; };
    let ssm_group = std.net.SocketAddr.v4(232, 42, 17, 7, endpoint.port);
    let source = std.net.SocketAddr.loopback_v4(0);
    match (bound.join_multicast_source(ssm_group, aa, iface)) {
        Err(.InvalidInput) => { println("source-port"); }, _ => {}
    }
    let other_source = std.net.SocketAddr.v4(127, 0, 0, 2, 0);
    let selective = try bound.join_multicast_source(ssm_group, other_source, iface) else { println("ssm-join-error"); return; };
    let m_sent = try a.send_to(buffer(1).slice(), ssm_group) else { return; };
    match (bound.recv_from_until(write m_buffer.slice_mut(), std.time.Deadline.after(std.time.Duration(50000000)))) {
        Err(.TimedOut) => { println("source-filtered"); }, _ => {}
    }
    let removed = try bound.leave_multicast_source(ssm_group, other_source, iface) else { return; };
    let selective = try bound.join_multicast_source(ssm_group, source, iface) else { return; };
    let m_sent = try a.send_to(buffer(1).slice(), ssm_group) else { return; };
    let datagram = try bound.recv_from_until(write m_buffer.slice_mut(), std.time.Deadline.after(std.time.Duration(1000000000))) else { println("ssm-recv-error"); return; };
    println(datagram.len == 1 && datagram.from.port == aa.port);
    let removed = try bound.leave_multicast_source(ssm_group, source, iface) else { return; };
    match (bound.join_multicast(group, iface)) { Err(.InvalidInput) => { println("wrong-port"); }, _ => {} }
    let closed_bound = try bound.close() else { return; };
    let rules = std.net.NetRestrictions.new();
    let bind_v4 = try rules.allow(std.net.NetOperation.UdpBind, std.net.SocketAddr.any_v4(0), 1, 65535) else { return; };
    let policy = try ctx.net.restrict(rules) else { return; };
    let restricted = try policy.udp_bind(endpoint) else { return; };
    match (restricted.join_multicast(multicast, iface)) { Err(.PermissionDenied) => { println("denied-join"); }, _ => {} }
    match (restricted.join_multicast_source(multicast, source, iface)) { Err(.PermissionDenied) => { println("denied-source-join"); }, _ => {} }
    let closed_restricted = try restricted.close() else { return; };
    let permission = try rules.allow(std.net.NetOperation.UdpJoinMulticast, multicast, endpoint.port, endpoint.port) else { return; };
    let allowed_policy = try ctx.net.restrict(rules) else { return; };
    let allowed_socket = try allowed_policy.udp_bind(endpoint) else { return; };
    let allowed_join = try allowed_socket.join_multicast(multicast, iface) else { return; };
    println("allowed-join");
    let allowed_close = try allowed_socket.close() else { return; };
    let payload = buffer(4); let write inbox = buffer(16);
    println(try a.send_to(payload.slice(), ba) else { return; });
    let got = try b.recv_from(write inbox.slice_mut()) else { return; };
    println(got.len); println(got.from.port == aa.port); println(inbox.slice()[0]);
    let empty = buffer(0); let write zero = buffer(0);
    println(try a.send_to(empty.slice(), ba) else { return; });
    let got_empty = try b.recv_from(write zero.slice_mut()) else { return; }; println(got_empty.len);
    let ignored = try a.send_to(payload.slice(), ba) else { return; };
    let write small = buffer(2);
    match (b.recv_from(write small.slice_mut())) { Err(.MessageTooLarge) => { println("truncated"); }, _ => { println("bad-truncation"); } }
    match (b.recv_from_until(write inbox.slice_mut(), std.time.Deadline.after(std.time.Duration(30000000)))) { Err(.TimedOut) => { println("timeout"); }, _ => { println("bad-timeout"); } }
    let token = core.cancellation.CancelToken.signaled(); token.cancel();
    match (a.send_to_cancellable(payload.slice(), ba, token, std.time.Deadline.never())) { Err(.Cancelled) => { println("cancel-send"); }, _ => { println("bad-cancel-send"); } }
    let sent = try a.send_to(payload.slice(), ba) else { return; };
    match (b.recv_from_cancellable(write inbox.slice_mut(), token, std.time.Deadline.never())) { Err(.Cancelled) => { println("cancel-recv"); }, _ => { println("bad-cancel-recv"); } }
    println((try b.recv_from(write inbox.slice_mut()) else { return; }).len);
    match (ctx.net.udp_bind_with_options(std.net.SocketAddr.loopback_v4(0), std.net.SocketBindOptions(true))) { Err(.InvalidInput) => { println("v4-options"); }, _ => { println("bad-v4-options"); } }
    let listener = try ctx.net.listen_with_options(std.net.SocketAddr.loopback_v4(0), 8, std.net.SocketBindOptions.new()) else { println("listen"); return; };
    let bound = try listener.local_addr() else { return; };
    let refused = std.net.SocketAddr.loopback_v4(0);
    {
        let refused_listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 4) else { return; };
        refused = try refused_listener.local_addr() else { return; };
    }
    let candidates: [std.net.SocketAddr] = [refused, bound];
    let stream = try ctx.net.connect_happy_until(candidates, std.time.Deadline.after(std.time.Duration(2000000000))) else { return; };
    let peer = try stream.peer_addr() else { return; };
    println(peer.port == bound.port);
    let named = try ctx.net.connect_host_happy_until("localhost", bound.port, std.time.Deadline.after(std.time.Duration(2000000000))) else { return; };
    let named_peer = try named.peer_addr() else { return; };
    println(named_peer.port == bound.port);
    let named_closed = try named.close() else { return; };
    await async_dial(ctx.net, candidates, bound.port);
    match (ctx.net.connect_happy_cancellable(candidates, token, std.time.Deadline.never())) {
        Err(.Cancelled) => { println("dial-cancelled"); }, _ => {}
    }
    let none = std.net.NetRestrictions.new();
    let cannot_connect = try ctx.net.restrict(none) else { return; };
    match (cannot_connect.connect_happy(candidates)) {
        Err(.PermissionDenied) => { println("dial-denied"); }, _ => {}
    }
    println(try stream.nodelay() else { return; });
    println(try stream.keepalive() else { return; });
    let done = try stream.set_nodelay(false) else { return; };
    let keep = try stream.set_keepalive(true) else { return; };
    println(try stream.nodelay() else { return; });
    println(try stream.keepalive() else { return; });
    let enable_nodelay = try stream.set_nodelay(true) else { return; };
    let disable_keepalive = try stream.set_keepalive(false) else { return; };
    println(try stream.nodelay() else { return; });
    println(try stream.keepalive() else { return; });
    let idle = try stream.set_keepalive_idle_seconds(30) else { return; };
    let interval = try stream.set_keepalive_interval_seconds(7) else { return; };
    let probes = try stream.set_keepalive_probe_count(4) else { return; };
    println((try stream.keepalive_idle_seconds() else { return; }) == 30);
    println((try stream.keepalive_interval_seconds() else { return; }) == 7);
    println((try stream.keepalive_probe_count() else { return; }) == 4);
    match (stream.set_keepalive_probe_count(0)) { Err(.InvalidInput) => { println("invalid-probes"); }, _ => {} }
    let send_tcp = try stream.set_send_buffer_size(16384) else { return; };
    let recv_tcp = try stream.set_receive_buffer_size(16384) else { return; };
    println((try stream.send_buffer_size() else { return; }) > 0);
    println((try stream.receive_buffer_size() else { return; }) > 0);
    let closed = try stream.close() else { return; };
    let ca = try a.close() else { return; }; let cb = try b.close() else { return; }; println("done");
}
"#;

const FAST_OPEN: &str = r#"import std.context;
import std.net;
import std.time;
import core.cancellation;
import alloc.array;

function main(ctx: std.context.ProcessContext): void {
    let options = std.net.SocketBindOptions.new();
    let endpoint = std.net.SocketAddr.loopback_v4(0);
    let token = core.cancellation.CancelToken.signaled(); token.cancel();
    let deadline = std.time.Deadline.after(std.time.Duration(3000000000));
    let initial = alloc.array.Array<u8>.new(); initial.push(42);
    let rules = std.net.NetRestrictions.new();
    let denied = try ctx.net.restrict(rules) else { return; };
    match (denied.listen_fast_open(endpoint, 4, options)) { Err(.PermissionDenied) => { println("listen-denied"); }, _ => {} }
    match (denied.connect_fast_open(endpoint, initial.slice())) { Err(.PermissionDenied) => { println("connect-denied"); }, _ => {} }
    match (ctx.net.connect_fast_open_cancellable(endpoint, initial.slice(), token, deadline)) {
        Err(.Cancelled) => { println("stopped"); }, _ => {}
    }
    match (ctx.net.listen_fast_open(endpoint, 4, options)) {
        Ok(listener) => {
            let addr = try listener.local_addr() else { return; };
            println(addr.port > 0);
            let stopped = core.cancellation.CancelToken.signaled(); stopped.cancel();
            match (await ctx.net.connect_fast_open_async_cancellable(addr, initial.slice(), stopped, deadline)) {
                Err(.Cancelled) => { println("async-stopped"); }, _ => {}
            }
            let expired = std.time.Deadline.after(std.time.Duration(0));
            match (await ctx.net.connect_fast_open_async_until(addr, initial.slice(), expired)) {
                Err(.TimedOut) => { println("async-expired"); }, _ => {}
            }
            match (await ctx.net.connect_fast_open_async_until(addr, initial.slice(), deadline)) {
                Ok(client) => {
                    if (client.initial_sent == 0) {
                        let sent = try client.stream.write_until(initial.slice(), deadline) else { return; };
                    }
                    let peer = try listener.accept_until(deadline) else { return; };
                    let data = alloc.array.Array<u8>.new(); data.push(0);
                    let received = try peer.read_until(write data.slice_mut(), deadline) else { return; };
                    println(received == 1 && data.slice()[0] == 42);
                    let duplicate_deadline = std.time.Deadline.after(std.time.Duration(30000000));
                    match (peer.read_until(write data.slice_mut(), duplicate_deadline)) {
                        Err(.TimedOut) => { println("no-duplicate"); }, _ => {}
                    }
                },
                Err(.Unsupported) => { println("unsupported-client"); },
                _ => {},
            }
        },
        Err(.Unsupported) => { println("unsupported-listener"); },
        _ => {},
    }
}
"#;

#[test]
fn tcp_fast_open_authority_and_initial_bytes() {
    let expected = if cfg!(any(target_os = "linux", windows)) {
        "listen-denied\nconnect-denied\nstopped\ntrue\nasync-stopped\nasync-expired\ntrue\nno-duplicate\n"
    } else {
        "listen-denied\nconnect-denied\nstopped\nunsupported-listener\n"
    };
    run_udp_program("tn_tcp_fast_open", FAST_OPEN, expected);
}

const TCP_OPTIONS: &str = r#"import std.context;
import std.net;

function main(ctx: std.context.ProcessContext): void {
    let listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 4) else { return; };
    let addr = try listener.local_addr() else { return; };
    let stream = try ctx.net.connect(addr) else { return; };
    match (stream.set_user_timeout_millis(4000)) {
        Ok(_) => {
            println((try stream.user_timeout_millis() else { return; }) == 4000);
            let reset = try stream.set_user_timeout_millis(0) else { return; };
            println((try stream.user_timeout_millis() else { return; }) == 0);
            match (stream.set_user_timeout_millis(0 - 1)) { Err(.InvalidInput) => { println("invalid"); }, _ => {} }
        },
        Err(.Unsupported) => {
            match (stream.user_timeout_millis()) { Err(.Unsupported) => { println("unsupported-timeout"); }, _ => {} }
        },
        _ => {},
    }
    match (stream.set_cork(true)) {
        Ok(_) => {
            println(try stream.cork() else { return; });
            let clear = try stream.set_cork(false) else { return; };
            println(!(try stream.cork() else { return; }));
        },
        Err(.Unsupported) => {
            match (stream.cork()) { Err(.Unsupported) => { println("unsupported-cork"); }, _ => {} }
        },
        _ => {},
    }
    match (stream.set_quick_ack(false)) {
        Ok(_) => {
            println(!(try stream.quick_ack() else { return; }));
            let enable = try stream.set_quick_ack(true) else { return; };
            println(try stream.quick_ack() else { return; });
        },
        Err(.Unsupported) => {
            match (stream.quick_ack()) { Err(.Unsupported) => { println("unsupported-quick-ack"); }, _ => {} }
        },
        _ => {},
    }
}
"#;

#[test]
fn advanced_tcp_options_are_observable() {
    let expected = if cfg!(target_os = "linux") {
        "true\ntrue\ninvalid\ntrue\ntrue\ntrue\ntrue\n"
    } else {
        "unsupported-timeout\nunsupported-cork\nunsupported-quick-ack\n"
    };
    run_udp_program("tn_tcp_options", TCP_OPTIONS, expected);
}

const PACKET_INFO: &str = r#"import std.context;
import std.net;
import std.time;
import core.cancellation;
import alloc.array;

function main(ctx: std.context.ProcessContext): void {
    let local = std.net.SocketAddr.LOCAL_ADDR(0);
    let target = std.net.SocketAddr.TARGET_ADDR(0);
    let sock = try ctx.net.udp_bind(local) else { return; };
    let bound = try sock.local_addr() else { return; };
    let sender = try ctx.net.udp_bind(target) else { return; };
    let sender_addr = try sender.local_addr() else { return; };
    let data = alloc.array.Array<u8>.new(); data.push(42);
    let destination = std.net.SocketAddr(target.family, target.high, target.low, bound.port, target.scope);
    let buffer = alloc.array.Array<u8>.new(); buffer.push(0);
    let deadline = std.time.Deadline.after(std.time.Duration(2000000000));
    match (sock.recv_packet_until(write buffer.slice_mut(), deadline)) {
        Err(.InvalidState) => { println("disabled"); }, _ => {}
    }
    let enabled = try sock.enable_packet_info() else { println("enable-error"); return; };
    let sent = try sender.send_to(data.slice(), destination) else { return; };
    let token = core.cancellation.CancelToken.signaled(); token.cancel();
    match (await sock.recv_packet_async_cancellable(write buffer.slice_mut(), token, deadline)) {
        Err(.Cancelled) => { println("cancelled"); }, _ => {}
    }
    let info = try await sock.recv_packet_async_until(write buffer.slice_mut(), deadline) else { println("receive-error"); return; };
    println(info.len == 1 && buffer.slice()[0] == 42 && info.from.port == sender_addr.port);
    println(info.destination.high == target.high && info.destination.low == target.low &&
        info.destination.port == bound.port && info.interface_index > 0);
    data.push(43);
    let sent = try sender.send_to(data.slice(), destination) else { return; };
    match (sock.recv_packet_until(write buffer.slice_mut(), deadline)) {
        Err(.MessageTooLarge) => { println("truncated"); }, _ => {}
    }
    let empty = alloc.array.Array<u8>.new();
    let sent = try sender.send_to(empty.slice(), destination) else { return; };
    println((try sock.recv_packet_until(write buffer.slice_mut(), deadline) else { return; }).len == 0);
    let short = std.time.Deadline.after(std.time.Duration(50000000));
    match (await sock.recv_packet_async_until(write buffer.slice_mut(), short)) {
        Err(.TimedOut) => { println("timeout"); }, _ => {}
    }
}
"#;

fn check_packet_info(tag: &str, local: &str, target: &str) {
    let program = PACKET_INFO
        .replace("LOCAL_ADDR", local)
        .replace("TARGET_ADDR", target);
    run_udp_program(
        tag,
        &program,
        "disabled\ncancelled\ntrue\ntrue\ntruncated\ntrue\ntimeout\n",
    );
}

#[test]
fn udp_packet_metadata_ipv4() {
    check_packet_info("tn_udp_packet_v4", "any_v4", "loopback_v4");
}

#[test]
fn udp_packet_metadata_ipv6() {
    check_packet_info("tn_udp_packet_v6", "any_v6", "loopback_v6");
}

#[test]
fn udp_packet_metadata_dual_stack() {
    check_packet_info("tn_udp_packet_dual", "any_v6", "loopback_v4");
}

const REUSE_PORT: &str = r#"import std.context;
import std.net;
function main(ctx: std.context.ProcessContext): void {
    let local = std.net.SocketAddr.loopback_v4(0);
    let options = std.net.SocketBindOptions.new();
    let rules = std.net.NetRestrictions.new();
    let denied = try ctx.net.restrict(rules) else { return; };
    match (denied.udp_bind_reuse_port(local, options)) { Err(.PermissionDenied) => { println("denied-udp"); }, _ => {} }
    match (denied.listen_reuse_port(local, 4, options)) { Err(.PermissionDenied) => { println("denied-tcp"); }, _ => {} }
    match (ctx.net.udp_bind_reuse_port(local, options)) {
        Ok(first) => {
            let bound = try first.local_addr() else { return; };
            let second = try ctx.net.udp_bind_reuse_port(bound, options) else { return; };
            println((try second.local_addr() else { return; }).port == bound.port);
            match (ctx.net.udp_bind(bound)) { Err(.AddressInUse) => { println("exclusive-udp"); }, _ => {} }
        },
        Err(.Unsupported) => { println("unsupported-udp"); },
        _ => {},
    }
    match (ctx.net.listen_reuse_port(local, 4, options)) {
        Ok(first) => {
            let bound = try first.local_addr() else { return; };
            let second = try ctx.net.listen_reuse_port(bound, 4, options) else { return; };
            println((try second.local_addr() else { return; }).port == bound.port);
            match (ctx.net.listen(bound, 4)) { Err(.AddressInUse) => { println("exclusive-tcp"); }, _ => {} }
        },
        Err(.Unsupported) => { println("unsupported-tcp"); },
        _ => {},
    }
}
"#;

#[test]
fn reuse_port_is_explicit_and_platform_specific() {
    let expected = if cfg!(target_os = "linux") {
        "denied-udp\ndenied-tcp\ntrue\nexclusive-udp\ntrue\nexclusive-tcp\n"
    } else {
        "denied-udp\ndenied-tcp\nunsupported-udp\nunsupported-tcp\n"
    };
    run_udp_program("tn_udp_reuse", REUSE_PORT, expected);
}

const CONNECTED: &str = r#"import std.context;
import std.net;
import std.time;
import core.cancellation;
import alloc.array;
function main(ctx: std.context.ProcessContext): void {
    let local = std.net.SocketAddr.loopback_v4(0);
    let peer = try ctx.net.udp_bind(local) else { return; };
    let addr = try peer.local_addr() else { return; };
    let stranger = try ctx.net.udp_bind(local) else { return; };
    let rules = std.net.NetRestrictions.new();
    let denied = try ctx.net.restrict(rules) else { return; };
    match (denied.udp_connect(local, addr)) { Err(.PermissionDenied) => { println("denied"); }, _ => {} }
    match (ctx.net.udp_connect(local, local)) { Err(.InvalidInput) => { println("invalid"); }, _ => {} }
    let send_rule = try rules.allow(.UdpSend, addr, addr.port, addr.port) else { return; };
    let send_only = try ctx.net.restrict(rules) else { return; };
    match (send_only.udp_connect(local, addr)) { Err(.PermissionDenied) => { println("bind-denied"); }, _ => {} }
    let local_addr = try ctx.net.udp_bind(local) else { return; };
    let requested = try local_addr.local_addr() else { return; };
    let release = try local_addr.close() else { return; };
    let bind_rule = try rules.allow(.UdpBind, requested, requested.port, requested.port) else { return; };
    let authorized = try ctx.net.restrict(rules) else { return; };
    let socket = try authorized.udp_connect(requested, addr) else { return; };
    let bound = try socket.local_addr() else { return; };
    println(bound.port == requested.port);
    println((try socket.peer_addr() else { return; }).port == addr.port);
    let bytes = alloc.array.Array<u8>.new();
    bytes.push(7); bytes.push(8);
    let buffer = alloc.array.Array<u8>.new(); buffer.push(0);
    let deadline = std.time.Deadline.after(std.time.Duration(3000000000));
    println((try socket.send_until(bytes.slice(), deadline) else { return; }) == 2);
    let received = try peer.recv_from_until(write bytes.slice_mut(), deadline) else { return; };
    println(received.from.port == bound.port);
    let rejected = try stranger.send_to(buffer.slice(), bound) else { return; };
    let filter_deadline = std.time.Deadline.after(std.time.Duration(50000000));
    match (socket.recv_until(write buffer.slice_mut(), filter_deadline)) {
        Err(.TimedOut) => { println("filtered"); }, _ => {}
    }
    let sent = try peer.send_to(buffer.slice(), bound) else { return; };
    let token = core.cancellation.CancelToken.signaled(); token.cancel();
    match (await socket.recv_async_cancellable(write buffer.slice_mut(), token, deadline)) {
        Err(.Cancelled) => { println("cancelled"); }, _ => {}
    }
    println((try await socket.recv_async_until(write buffer.slice_mut(), deadline) else { return; }) == 1);
    let oversized = try peer.send_to(bytes.slice(), bound) else { return; };
    match (socket.recv_until(write buffer.slice_mut(), deadline)) {
        Err(.MessageTooLarge) => { println("truncated"); }, _ => {}
    }
    let empty = alloc.array.Array<u8>.new();
    println((try await socket.send_async_until(empty.slice(), deadline) else { return; }) == 0);
    println((try peer.recv_from_until(write buffer.slice_mut(), deadline) else { return; }).len == 0);
    let finished = try socket.close() else { return; };
    println("done");
}
"#;

#[test]
fn connected_udp_enforces_peer_and_datagram_boundaries() {
    run_udp_program(
        "tn_udp_connected",
        CONNECTED,
        "denied\ninvalid\nbind-denied\ntrue\ntrue\ntrue\ntrue\nfiltered\ncancelled\ntrue\ntruncated\ntrue\ntrue\ndone\n",
    );
}

#[test]
fn datagram_boundaries_stops_and_options_are_observable() {
    run_udp_program("tn_udp_options", PROGRAM, EXISTING_OUTPUT);
}

fn run_udp_program(tag: &str, program: &str, expected: &str) {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let scratch = Scratch::new(tag);
    let src = scratch.path().join("udp.tn");
    std::fs::write(&src, program).unwrap();
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "udp.exe" } else { "udp" });
    let tn = std::env::var_os("TN_TEST_TN")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for no_gc in [false, true] {
        let mut build = Command::new(&tn);
        build.arg("build").arg(&src).arg("-o").arg(&exe);
        build.args(network_profiles::flags(no_gc, "-O0"));
        let built = build.output().unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let out = run_bounded(Command::new(&exe));
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            expected
        );
    }
}

const EXISTING_OUTPUT: &str = "raw-protocol\nraw-port\nraw-denied\ntrue\ntrue\ninvalid-hops\ntrue\ntrue\nfalse\ntrue\ntrue\ninvalid-size\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\nsource-port\nsource-filtered\ntrue\nwrong-port\ndenied-join\ndenied-source-join\nallowed-join\n4\n4\ntrue\n7\n0\n0\ntruncated\ntimeout\ncancel-send\ncancel-recv\n4\nv4-options\ntrue\ntrue\ntrue\ntrue\nasync-cancelled\ndial-cancelled\ndial-denied\ntrue\nfalse\nfalse\ntrue\ntrue\nfalse\ntrue\ntrue\ntrue\ninvalid-probes\ntrue\ntrue\ndone\n";

fn run_bounded(mut command: Command) -> std::process::Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(30) {
            child.kill().unwrap();
            let out = child.wait_with_output().unwrap();
            panic!(
                "network program stalled: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}
