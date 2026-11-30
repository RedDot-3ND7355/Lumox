//! navigator.geolocation for pages: Servo asks the user first (Lumox's
//! permission prompt), then asks this delegate for a position, which comes
//! from Windows Location (Windows.Devices.Geolocation) on a worker thread.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};

use servo::{GeolocationDelegate, PositionRequest, PositionWatch, WebView};

/// (latitude, longitude, accuracy in metres, altitude)
type Fix = Result<(f64, f64, f64, Option<f64>), String>;

pub struct LumoxGeolocation {
    pending: RefCell<Vec<PositionRequest>>,
    watches: RefCell<Vec<PositionWatch>>,
    busy: Cell<bool>,
    result: Arc<Mutex<Option<Fix>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl LumoxGeolocation {
    pub fn new(wake: Box<dyn Fn() + Send + Sync>) -> Self {
        Self {
            pending: RefCell::new(Vec::new()),
            watches: RefCell::new(Vec::new()),
            busy: Cell::new(false),
            result: Arc::new(Mutex::new(None)),
            wake: Arc::from(wake),
        }
    }

    /// Ask Windows for a position (one lookup at a time).
    fn look_up(&self) {
        if self.busy.replace(true) {
            return;
        }
        let out = self.result.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let fix = position();
            if let Ok(mut slot) = out.lock() {
                *slot = Some(fix);
            }
            wake();
        });
    }

    /// Answer waiting requests once Windows has replied (called every frame).
    pub fn poll(&self) {
        if !self.busy.get() {
            return;
        }
        let Some(fix) = self.result.lock().ok().and_then(|mut s| s.take()) else {
            return;
        };
        self.busy.set(false);
        let requests: Vec<PositionRequest> = self.pending.borrow_mut().drain(..).collect();
        let watches: Vec<PositionWatch> = self.watches.borrow_mut().drain(..).collect();
        match fix {
            Ok((lat, lon, accuracy, altitude)) => {
                let data = || {
                    let mut d = servo::GeolocationPositionData::new(lat, lon, accuracy.max(0.0));
                    d.altitude = altitude;
                    d
                };
                for r in requests {
                    r.success(data());
                }
                for w in watches {
                    w.update(data());
                }
            }
            Err(message) => {
                for r in requests {
                    r.failure(servo::GeolocationError::position_unavailable(
                        message.clone(),
                    ));
                }
                for w in watches {
                    w.error(servo::GeolocationError::position_unavailable(
                        message.clone(),
                    ));
                }
            }
        }
    }
}

impl GeolocationDelegate for LumoxGeolocation {
    fn request_position(&self, _webview: WebView, request: PositionRequest) {
        self.pending.borrow_mut().push(request);
        self.look_up();
    }

    /// Watches get the current position once (Lumox doesn't track movement).
    fn start_watch(&self, _webview: WebView, watch: PositionWatch) {
        self.watches.borrow_mut().push(watch);
        self.look_up();
    }
}

#[cfg(windows)]
fn position() -> Fix {
    use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
    let access = Geolocator::RequestAccessAsync()
        .and_then(|op| op.join())
        .map_err(|e| e.to_string())?;
    if access != GeolocationAccessStatus::Allowed {
        return Err(
            "Location is turned off for apps in Windows Settings › Privacy & security › Location."
                .into(),
        );
    }
    let locator = Geolocator::new().map_err(|e| e.to_string())?;
    let fix = locator
        .GetGeopositionAsync()
        .and_then(|op| op.join())
        .map_err(|e| e.to_string())?;
    let coordinate = fix.Coordinate().map_err(|e| e.to_string())?;
    let accuracy = coordinate.Accuracy().map_err(|e| e.to_string())?;
    let point = coordinate
        .Point()
        .and_then(|p| p.Position())
        .map_err(|e| e.to_string())?;
    Ok((
        point.Latitude,
        point.Longitude,
        accuracy,
        Some(point.Altitude),
    ))
}

#[cfg(not(windows))]
fn position() -> Fix {
    Err("Location isn't available on this system.".into())
}
