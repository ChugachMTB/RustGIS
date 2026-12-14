//! A window shows an opened project before its rasters are read from their files: they are read
//! on a thread of their own and land as the window draws its frames, with the status row's Cancel
//! (#4383). The command line and Python still wait for them.

use super::*;
use rustgis_data::raster::{ColorHint, Crs, GeoTransform, Raster, geotiff};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// A directory of its own for one test's files, removed when it goes, whether the test passed.
struct Dir(std::path::PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("rustgis-4383-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn dem() -> Raster {
    let gt = GeoTransform { origin_x: 600_000.0, origin_y: 7_750_000.0, pixel_width: 30.0, pixel_height: -30.0 };
    let z = (0..30).map(|i| 800.0 + (i % 6) as f32 * 12.0).collect();
    Raster::new("dem", 6, 5, vec![z], gt, Crs::from_epsg(32606).unwrap(), Some(-9999.0), ColorHint::Gray, "Float32").unwrap()
}

/// A project of one raster layer read from `dem.tif` beside it, saved in `dir`.
fn saved_project(dir: &Dir) -> (std::path::PathBuf, std::path::PathBuf) {
    let tif = dir.0.join("dem.tif");
    std::fs::write(&tif, geotiff::write(&dem(), 0).unwrap()).unwrap();
    let mut s = Session::new(Project::default());
    s.run("layer.addData", &json!({"path": tif})).unwrap();
    let path = dir.0.join("project.rgis");
    s.run("project.save", &json!({"path": path})).unwrap();
    (path, tif)
}

/// A session as the desktop's window is: it doesn't wait for reads that land as it draws.
fn window() -> Session {
    let mut s = Session::new(Project::default());
    s.in_place_wait = false;
    s
}

fn raster(s: &Session) -> &rustgis_map::raster::RasterLayer {
    s.map().layers.iter().find_map(|l| l.raster.as_ref()).unwrap()
}

/// Draws frames as the window does ([`Session::notice_landed_rasters`]), until no raster is
/// being read: without the map being drawn.
fn frames_until_landed(s: &mut Session) {
    let deadline = web_time::Instant::now() + std::time::Duration::from_secs(30);
    while raster(s).is_reading() {
        assert!(web_time::Instant::now() < deadline, "the raster never landed");
        s.notice_landed_rasters();
        std::thread::sleep(std::time::Duration::from_millis(10)); // test-wait: a frame of the window, 10 ms on
    }
    s.notice_landed_rasters();
}

fn failures(s: &Session) -> Vec<String> {
    s.notices.iter().filter(|n| n.error && n.text.contains("couldn't be read")).map(|n| n.text.to_string()).collect()
}

/// Holds the raster read's thread at its first look at Cancel until the test releases it, so the
/// test sees the read under way. Other threads (a header probe's) pass.
struct Hold(Mutex<Option<Receiver<()>>>);

impl Hold {
    fn new() -> (Arc<Hold>, Sender<()>) {
        let (release, held) = channel();
        (Arc::new(Hold(Mutex::new(Some(held)))), release)
    }
}

impl rustgis_data::progress::Probe for Hold {
    fn cancelled(&self) -> bool {
        if std::thread::current().name() != Some("Raster read") {
            return false;
        }
        let held = self.0.lock().unwrap().take();
        // test-wait: the test releases the read once it has looked at it under way.
        held.is_some_and(|held| held.recv_timeout(std::time::Duration::from_secs(30)).is_err())
    }
    fn begin(&self, _: u64) {}
    fn advance(&self, _: u64) {}
}

/// Opens `path` in `s` with its raster reads held until `release` is sent.
fn open_held(s: &mut Session, path: &std::path::Path) -> Sender<()> {
    let (hold, release) = Hold::new();
    let installed = rustgis_data::progress::install(Some(hold));
    s.run("project.open", &json!({"path": path})).unwrap();
    drop(installed);
    release
}

#[test]
fn a_window_shows_the_project_before_its_rasters_land() {
    let dir = dir("lands");
    let (path, _) = saved_project(&dir);
    let mut s = window();
    let release = open_held(&mut s, &path);
    // The project is in, its raster still being read: said to be loading, with Cancel.
    let rl = raster(&s);
    assert!(rl.data.is_none() && rl.is_reading() && rl.loading() && rl.overview_reading());
    assert!(rl.overview_progress().is_some(), "the status row offers Cancel");
    let pending = crate::cmd::raster::pixels_of(Some(rl), "dem", String::new).unwrap_err();
    assert!(pending.contains(crate::cmd::raster::OVERVIEW_PENDING), "{pending}");
    release.send(()).unwrap();
    frames_until_landed(&mut s);
    let rl = raster(&s);
    let d = rl.data.as_ref().unwrap();
    assert_eq!((d.width, d.height), (6, 5));
    assert!(rl.error.is_none() && rl.overview_progress().is_none() && !rl.loading());
    // Kept drawn from the frame cache once it has landed, as a raster read on the window is.
    assert!(rl.look().is_some());
    assert!(failures(&s).is_empty(), "{:?}", failures(&s));
}

#[test]
fn a_cancelled_raster_read_is_said_and_reload_data_reads_it() {
    let dir = dir("cancel");
    let (path, _) = saved_project(&dir);
    let mut s = window();
    let release = open_held(&mut s, &path);
    raster(&s).cancel_overview();
    release.send(()).unwrap();
    frames_until_landed(&mut s);
    let rl = raster(&s);
    assert!(rl.data.is_none() && rl.error.as_deref().is_some_and(|e| e.contains("cancelled")), "{:?}", rl.error);
    // Said once, as a file read whole rather than read in place.
    s.notice_landed_rasters();
    let said = failures(&s);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("couldn't be read: ") && !said[0].contains("in place"), "{}", said[0]);
    s.run("layer.reloadData", &json!({"layer": s.map().layers[0].id})).unwrap();
    frames_until_landed(&mut s);
    assert!(raster(&s).data.is_some(), "{:?}", raster(&s).error);
}

#[test]
fn a_project_opened_again_while_its_rasters_are_read_takes_only_its_own() {
    let dir = dir("replaced");
    let (path, _) = saved_project(&dir);
    let mut s = window();
    let first = open_held(&mut s, &path);
    // Opened again while the first project's raster is still being read.
    assert!(raster(&s).is_reading() && raster(&s).data.is_none());
    s.run("project.open", &json!({"path": path})).unwrap();
    // The first project's read, let go now its layer is gone, lands nowhere. Its thread may not
    // have reached its first look at Cancel before the second open cancelled it, and then ended
    // without waiting to be let go: nothing is held then.
    let _ = first.send(());
    frames_until_landed(&mut s);
    assert!(raster(&s).data.is_some(), "{:?}", raster(&s).error);
    assert_eq!(s.map().layers.len(), 1);
    assert!(failures(&s).is_empty(), "{:?}", failures(&s));
}

#[test]
fn the_command_line_still_waits_for_rasters() {
    let dir = dir("waits");
    let (path, tif) = saved_project(&dir);
    let mut s = Session::new(Project::default());
    s.run("project.open", &json!({"path": path})).unwrap();
    let rl = raster(&s);
    assert!(rl.data.is_some() && !rl.is_reading());
    // A read waited for gives its pixels at once, and its failure to its caller, not a notice.
    let mut rl = rl.clone();
    rl.reload().unwrap();
    assert!(rl.data.is_some() && !rl.is_reading());
    std::fs::remove_file(&tif).unwrap();
    let mut s = Session::new(Project::default());
    s.run("project.open", &json!({"path": path})).unwrap();
    s.notice_landed_rasters();
    assert!(raster(&s).error.is_some());
    assert!(failures(&s).is_empty(), "{:?}", failures(&s));
}

#[test]
fn rasters_the_project_holds_are_in_as_it_opens() {
    use base64::Engine;
    let mut held = Session::new(Project::default());
    let data = base64::engine::general_purpose::STANDARD.encode(geotiff::write(&dem(), 0).unwrap());
    held.run("layer.addDataBytes", &json!({"fileName": "dem.tif", "data": data})).unwrap();
    assert!(raster(&held).embedded.is_some());
    let text = serde_json::to_string(&held.project).unwrap();
    let mut s = window();
    s.run("project.openText", &json!({"text": text})).unwrap();
    let rl = raster(&s);
    assert!(rl.data.is_some() && !rl.is_reading(), "{:?}", rl.error);
}

#[test]
fn a_raster_file_gone_since_the_project_was_saved_is_said_once() {
    let dir = dir("gone");
    let (path, tif) = saved_project(&dir);
    std::fs::remove_file(&tif).unwrap();
    let mut s = window();
    s.run("project.open", &json!({"path": path})).unwrap();
    frames_until_landed(&mut s);
    s.notice_landed_rasters();
    let said = failures(&s);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("dem: couldn't be read: "), "{}", said[0]);
}

/// Lets a held read go after a moment, from another thread, while the test's command waits for it.
fn release_soon(release: Sender<()>) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300)); // test-wait: the command reaches its wait before the read is let go
            let _ = release.send(());
        })
        .unwrap()
}

/// A script whose first line opens a project and whose next reads its raster: no frame lands the
/// raster between its lines, so the open reads it, waited for, as before #4383.
#[test]
fn a_script_that_opens_a_project_has_its_rasters_for_its_next_line() {
    let dir = dir("script");
    let (path, _) = saved_project(&dir);
    let mut s = window();
    let script = format!("project.open {}\nraster.symbology {}", json!({"path": path}), json!({"type": "shadedRelief"}));
    s.run("script.run", &json!({"script": script})).unwrap();
    let rl = raster(&s);
    assert!(rl.data.is_some() && !rl.is_reading(), "{:?}", rl.error);
}

/// An export of a map whose raster is still being read waits for it, as for one read in place.
#[test]
fn an_export_waits_for_a_raster_still_being_read() {
    let dir = dir("export");
    let (path, _) = saved_project(&dir);
    let mut s = window();
    let release = open_held(&mut s, &path);
    assert!(raster(&s).is_reading());
    let releaser = release_soon(release);
    let out = dir.0.join("map.png");
    s.run("share.exportMap", &json!({"path": out, "width": 64, "height": 48})).unwrap();
    releaser.join().unwrap();
    assert!(raster(&s).data.is_some(), "the export waited for it: {:?}", raster(&s).error);
    assert!(out.exists());
}

/// The terrain's DEM is hidden, as it usually is, and still being read: the export waits for it
/// rather than drawing the map flat without a word.
#[test]
fn an_export_waits_for_a_hidden_terrain_dem_still_being_read() {
    let dir = dir("terrain");
    let tif = dir.0.join("dem.tif");
    std::fs::write(&tif, geotiff::write(&dem(), 0).unwrap()).unwrap();
    let mut s = Session::new(Project::default());
    s.run("layer.addData", &json!({"path": tif})).unwrap();
    s.run("map.terrain", &json!({"layer": "dem"})).unwrap();
    s.run("layer.visibility", &json!({"layer": "dem", "visible": false})).unwrap();
    s.run("map.setPitch", &json!({"pitch": 45})).unwrap();
    let path = dir.0.join("project.rgis");
    s.run("project.save", &json!({"path": path})).unwrap();
    let mut s = window();
    let release = open_held(&mut s, &path);
    assert!(raster(&s).is_reading() && s.map().view.terrain.is_some() && !s.map().layers[0].visible);
    let releaser = release_soon(release);
    s.run("share.exportMap", &json!({"path": dir.0.join("map.png"), "width": 64, "height": 48})).unwrap();
    releaser.join().unwrap();
    assert!(raster(&s).data.is_some(), "the export waited for its terrain: {:?}", raster(&s).error);
}
