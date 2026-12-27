//! The file with the paired devices.

use std::fs;
use std::io::ErrorKind;
use std::sync::Arc;

use super::mac::{Folder, Mac, times};
use crate::server::{read_store, write_store};
use crate::{DeviceId, Key, Options, Server};

#[test]
fn the_devices_are_there_after_a_restart() {
    let mac = Mac::new();
    let (phone, gone) = (mac.pair("Pixel"), mac.pair("Gone"));
    drop(mac.session(&phone));
    mac.server.remove(&gone.device_id).unwrap();
    let mac = Mac::at(mac.stop(), times());
    let devices = mac.server.devices();
    assert_eq!(devices.len(), 1);
    assert_eq!((devices[0].id, devices[0].name.as_str()), (phone.device_id, "Pixel"));
    assert!(mac.connect(&phone).is_ok());
    assert!(mac.connect(&gone).is_err());
}

#[test]
fn what_is_written_is_read_again() {
    let folder = Folder::new();
    let path = folder.path().join("a/b/devices.json");
    assert_eq!(read_store(&path).unwrap(), []);
    write_store(&path, Vec::new()).unwrap();
    assert_eq!(read_store(&path).unwrap(), []);
    let text = format!(r#"{{"version":1,"devices":[{{"id":"{}","name":"Máy","key":"{}","paired_at":5,"last_seen":6}}]}}"#, "0a".repeat(16), "0b".repeat(32));
    fs::write(&path, &text).unwrap();
    let records = read_store(&path).unwrap();
    assert_eq!((records[0].id, &records[0].key, records[0].name.as_str()), (DeviceId([10; 16]), &Key([11; 32]), "Máy"));
    write_store(&path, records.clone()).unwrap();
    assert_eq!(read_store(&path).unwrap(), records);
    let written: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(written, serde_json::from_str::<serde_json::Value>(&text).unwrap());
    // Nothing is left beside it.
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_keys() {
    use std::os::unix::fs::PermissionsExt;
    let mac = Mac::new();
    mac.pair("Phone");
    let path = mac.folder.path().join("remote/devices.json");
    let mode = || fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(), 0o600);
    // Also when it could be read by others before.
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    mac.pair("Other");
    assert_eq!(mode(), 0o600);
}

#[test]
fn a_file_that_is_not_understood_stops_the_start_and_is_left_as_it_is() {
    let folder = Folder::new();
    let path = folder.path().join("devices.json");
    let host = Mac::new().host.clone();
    for text in ["", "{", r#"{"version":2,"devices":[]}"#, r#"{"version":1,"devices":[{"id":"short"}]}"#] {
        fs::write(&path, text).unwrap();
        let options = Options { port: 0, store: path.clone(), mac_name: "Studio".into(), nyx_version: "1".into() };
        let setup = crate::server::Setup { timing: times(), loopback: true };
        let error = Server::start_with(options, Arc::clone(&host) as _, setup).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(error.to_string().contains("devices.json"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}
