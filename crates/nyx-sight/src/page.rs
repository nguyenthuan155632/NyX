//! One page (tab) of the browser.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::base64;
use crate::cdp::{Connection, Events, result};
use crate::coords::Rect;
use crate::error::{Error, Result};

const CALL: Duration = Duration::from_secs(15);

/// Size of the page in CSS pixels, and device pixels for each of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Viewport {
            width: 1920,
            height: 1080,
            scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Png,
    /// With its quality, 0 to 100.
    Jpeg(u8),
}

impl Encoding {
    /// Its name and quality as call parameters.
    pub(crate) fn params(self) -> Value {
        match self {
            Encoding::Png => json!({"format": "png"}),
            Encoding::Jpeg(q) => json!({"format": "jpeg", "quality": q}),
        }
    }
}

/// A page of a [`Browser`](crate::Browser). Clones are the same page.
#[derive(Clone)]
pub struct Page {
    connection: Connection,
    session: String,
    target: String,
}

impl Page {
    /// In the browser context `context`, or the browser's own one. `made` is
    /// told the target as soon as there is one.
    pub(crate) fn open(
        connection: &Connection,
        viewport: Viewport,
        context: Option<&str>,
        made: impl FnOnce(&str),
    ) -> Result<Page> {
        let text = |v: Value, key: &str| match v[key].as_str() {
            Some(s) => Ok(s.to_string()),
            None => Err(Error::Bad(format!("no {key}"))),
        };
        let mut blank = json!({"url": "about:blank"});
        if let Some(context) = context {
            blank["browserContextId"] = context.into();
        }
        let created = connection.call(None, "Target.createTarget", blank, CALL)?;
        let target = text(created, "targetId")?;
        made(&target);
        let attach = json!({"targetId": target, "flatten": true});
        let attached = connection.call(None, "Target.attachToTarget", attach, CALL)?;
        let page = Page {
            connection: connection.clone(),
            session: text(attached, "sessionId")?,
            target,
        };
        page.call("Page.enable", json!({}))?;
        // Otherwise the browser stops drawing a page as soon as another one
        // is opened, and a watch on it would take that for stillness.
        page.call(
            "Emulation.setFocusEmulationEnabled",
            json!({"enabled": true}),
        )?;
        page.set_viewport(viewport)?;
        Ok(page)
    }

    /// Calls a protocol method on this page.
    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.connection
            .call(Some(&self.session), method, params, CALL)
    }

    /// Sends a call without waiting for its reply.
    pub fn send(&self, method: &str, params: Value) -> Result<()> {
        self.connection.send(Some(&self.session), method, params)
    }

    /// The connection this page is on, and its session and target there.
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn session(&self) -> &str {
        &self.session
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn subscribe(&self, methods: &'static [&'static str]) -> Events {
        self.connection.subscribe(Some(&self.session), methods)
    }

    pub fn set_viewport(&self, v: Viewport) -> Result<()> {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": v.width, "height": v.height,
                "deviceScaleFactor": v.scale, "mobile": false,
            }),
        )?;
        Ok(())
    }

    /// Starts loading an address; does not wait for the page to finish.
    pub fn navigate(&self, url: &str) -> Result<()> {
        let r = self.call("Page.navigate", json!({ "url": url }))?;
        match r["errorText"].as_str() {
            Some(why) => Err(Error::Protocol {
                method: "Page.navigate".into(),
                message: why.into(),
            }),
            None => Ok(()),
        }
    }

    /// Replaces the document with the given HTML.
    pub fn set_content(&self, html: &str) -> Result<()> {
        let tree = self.call("Page.getFrameTree", json!({}))?;
        let frame = &tree["frameTree"]["frame"]["id"];
        self.call(
            "Page.setDocumentContent",
            json!({"frameId": frame, "html": html}),
        )?;
        Ok(())
    }

    /// Runs a script in the page and returns its value.
    pub fn evaluate(&self, script: &str) -> Result<Value> {
        let r = self.call(
            "Runtime.evaluate",
            json!({"expression": script, "returnByValue": true, "awaitPromise": true}),
        )?;
        if let Some(thrown) = r.get("exceptionDetails") {
            let what = &thrown["exception"]["description"];
            return Err(Error::Protocol {
                method: "Runtime.evaluate".into(),
                message: what.as_str().unwrap_or("the script failed").into(),
            });
        }
        Ok(r["result"]["value"].clone())
    }

    /// An image of the viewport, or of a part of it given in CSS pixels from
    /// its top left corner, as the encoded file.
    pub fn screenshot(&self, part: Option<Rect<f64>>, encoding: Encoding) -> Result<Vec<u8>> {
        let mut params = encoding.params();
        params["optimizeForSpeed"] = true.into();
        if let Some(r) = part {
            // The clip is counted from the top of the document.
            let m = self.call("Page.getLayoutMetrics", json!({}))?;
            let view = &m["cssVisualViewport"];
            let scrolled = |key: &str| view[key].as_f64().unwrap_or(0.0);
            params["clip"] = json!({
                "x": r.x + scrolled("pageX"), "y": r.y + scrolled("pageY"),
                "width": r.width, "height": r.height, "scale": 1,
            });
        }
        #[derive(Deserialize)]
        struct Shot<'a> {
            data: &'a str,
        }
        let method = "Page.captureScreenshot";
        let reply = self
            .connection
            .exchange(Some(&self.session), method, params, CALL)?;
        let shot: Shot = result(method, &reply)?;
        let mut out = Vec::new();
        base64::decode(shot.data.as_bytes(), &mut out)?;
        Ok(out)
    }

    /// Closes the page.
    pub fn close(self) -> Result<()> {
        let target = json!({"targetId": self.target});
        self.connection
            .call(None, "Target.closeTarget", target, CALL)?;
        Ok(())
    }
}
