use hypr_canvas::{config::Config, control::parse, daemon::Daemon, ipc::Hypr};
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::time::Duration;

#[test]
fn parked_window_moves_before_zoom_dispatch_and_missing_plugin_does_not_break_pan() {
    let dir = std::env::temp_dir().join(format!("hypr-canvas-zoom-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let socket = UnixListener::bind(dir.join(".socket.sock")).unwrap();
    let monitor = r#"[{"x":100,"y":0,"width":1000,"height":800,"reserved":[0,40,0,0],"activeWorkspace":{"id":1}}]"#;
    let other = monitor.replace("\"id\":1", "\"id\":2");
    let client = r#"[{"address":"0xa","mapped":true,"floating":true,"workspace":{"id":1},"at":[1500,100],"size":[50,50]}]"#;
    let placed = client.replace("1500", "1400");
    let server = std::thread::spawn(move || {
        let exchange = |request: &str, reply: &str| {
            let (mut stream, _) = socket.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut received = vec![0; request.len()];
            stream.read_exact(&mut received).unwrap();
            assert_eq!(String::from_utf8(received).unwrap(), request);
            stream.write_all(reply.as_bytes()).unwrap();
        };
        let frame = |mon: &str, windows: &str, dispatch: &str, reply: &str| {
            exchange("j/monitors", mon);
            exchange("j/clients", windows);
            if !dispatch.is_empty() {
                exchange(&format!("[[BATCH]]{dispatch}"), reply);
            }
        };
        frame(monitor, client, "", "");
        frame(
            monitor,
            client,
            r#"/dispatch hl.dsp.window.move({ window = "address:0xa", x = 1400, y = 100, relative = false });/dispatch function() hl.plugin.canvas.zoom(0.5, 600, 400) end"#,
            "ok\n\n\nok",
        );
        frame(
            &other,
            placed.as_str(),
            "/dispatch function() hl.plugin.canvas.zoom(1, 600, 400) end",
            "ok",
        );
        frame(
            monitor,
            &placed,
            "/dispatch function() hl.plugin.canvas.zoom(0.5, 600, 400) end",
            "ok",
        );
        frame(
            monitor,
            &placed,
            "/dispatch function() hl.plugin.canvas.zoom(1, 600, 400) end",
            "attempt to index a nil value (field 'canvas')",
        );
        frame(monitor, &placed, "", "");
        frame(
            monitor,
            &placed,
            r#"/dispatch hl.dsp.window.move({ window = "address:0xa", x = 1000, y = 100, relative = false })"#,
            "ok",
        );
    });
    let mut cfg = Config::default();
    cfg.zoom_cursor = false;
    let mut daemon = Daemon::new(Hypr::at(dir.clone()), cfg);
    let run = |d: &mut Daemon, cmd| d.handle(parse(cmd).unwrap());
    run(&mut daemon, "pan right 100").unwrap();
    run(&mut daemon, "zoom set 0.5").unwrap();
    daemon.on_event("workspacev2>>2,2").unwrap();
    daemon.on_event("workspacev2>>1,1").unwrap();
    assert_eq!(
        run(&mut daemon, "zoom reset").unwrap_err().to_string(),
        "zoom: plugin canvas not loaded"
    );
    assert!(run(&mut daemon, "status").unwrap().ends_with("zoom=1"));
    run(&mut daemon, "pan right").unwrap();
    server.join().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
