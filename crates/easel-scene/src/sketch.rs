//! A time-sampled JavaScript drawing. QuickJS has no host modules or asset loader.
use crate::{
    compile::{compile, AssetCache, Compiled, NoAssets},
    scene::{Error, Scene},
};
use easel_gfx::Image;
use rquickjs::{CatchResultExt, Context, Function, Runtime};
use serde_json::Value;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(crate) struct Sketch {
    ctx: Context,
    deadline: Arc<Mutex<Instant>>,
}

impl Sketch {
    pub(crate) fn new(source: &str) -> Result<Self, Error> {
        if source.len() > 256 * 1024 {
            return Err(Error("sketch source exceeds 256 KiB".into()));
        }
        let rt = Runtime::new().map_err(|e| Error(e.to_string()))?;
        rt.set_memory_limit(16 * 1024 * 1024);
        rt.set_max_stack_size(256 * 1024);
        let deadline = Arc::new(Mutex::new(Instant::now() + Duration::from_millis(200)));
        let end = deadline.clone();
        rt.set_interrupt_handler(Some(Box::new(move || {
            Instant::now() >= *end.lock().expect("deadline")
        })));
        let ctx = Context::full(&rt).map_err(|e| Error(e.to_string()))?;
        // Define the authored function inside the sampling closure so its local
        // variables start fresh on seeks, restarts and contact sheet samples.
        let body = format!(
            "{}\nfunction renderSketch(seconds) {{\n{source}\nreturn sample(seconds,draw);\n}}",
            include_str!("sketch.js")
        );
        ctx.with(|js| {
            js.eval::<(), _>(body)
                .catch(&js)
                .map_err(|e| Error(format!("sketch: {e}")))
        })?;
        Ok(Self { ctx, deadline })
    }

    pub(crate) fn frame(&self, t: f64) -> Result<(Scene, Compiled, AssetCache), Error> {
        *self.deadline.lock().expect("deadline") = Instant::now() + Duration::from_millis(200);
        let json = self.ctx.with(|js| {
            let paint: Function = js
                .globals()
                .get("renderSketch")
                .catch(&js)
                .map_err(|e| Error(e.to_string()))?;
            paint
                .call::<_, String>((t,))
                .catch(&js)
                .map_err(|e| Error(format!("sketch at {t:.2}s: {e}")))
        })?;
        if json.len() > 2 * 1024 * 1024 {
            return Err(Error("sketch frame exceeds 2 MiB".into()));
        }
        let mut doc: Value = serde_json::from_str(&json).map_err(|e| Error(e.to_string()))?;
        let mut assets = AssetCache::new(NoAssets);
        if let Some(layers) = doc.as_object_mut().and_then(|obj| obj.remove("bitmaps")) {
            for (i, layer) in layers
                .as_array()
                .ok_or_else(|| Error("invalid bitmap list".into()))?
                .iter()
                .enumerate()
            {
                assets.insert_image(format!("bitmap-{i}"), decode_bitmap(layer)?);
            }
        }
        let scene = Scene::from_value(&doc, 0.0)?;
        // No file-backed asset resolver is reachable from a generated drawing.
        let compiled = compile(&scene, &mut assets)?;
        Ok((scene, compiled, assets))
    }
}

fn decode_bitmap(layer: &Value) -> Result<Image, Error> {
    let invalid =
        || Error("bitmap needs dimensions and one packed RGB integer or null per pixel".into());
    let dimension = |i: usize| {
        layer[i]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(invalid)
    };
    let (w, h) = (dimension(0)?, dimension(1)?);
    let pixels = layer[2].as_array().ok_or_else(invalid)?;
    if w.checked_mul(h)
        .is_none_or(|n| n == 0 || n > 131072 || n as usize != pixels.len())
    {
        return Err(invalid());
    }
    let mut bytes = Vec::with_capacity(pixels.len() * 4);
    for pixel in pixels {
        if pixel.is_null() {
            bytes.extend([0; 4]);
            continue;
        }
        let rgb = pixel
            .as_u64()
            .filter(|n| *n <= 0xffffff)
            .ok_or_else(invalid)?;
        bytes.extend([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255]);
    }
    Image::from_rgba(w, h, &bytes).map_err(Error)
}

#[cfg(test)]
mod tests {
    use crate::{Animator, NoAssets, Reply, Script};
    use serde_json::json;

    #[test]
    fn arbitrary_pixel_frames_seek_and_reject_a_failed_replacement() {
        let source = "function draw(t){size(8,8);clear('#000');bitmap(0,0,8,8,(x,y)=>x===Math.floor(t) && y===3?0xff0000:null)}";
        let mut anim = Animator::new(NoAssets);
        let mut script = Script::from_values(vec![json!({"op":"sketch","source":source})]).unwrap();
        script.run_to(&mut anim, 2.0).unwrap();
        assert_eq!(anim.frame(8, 8).pixel(2, 3).r, 255);
        assert_eq!(anim.frame(8, 8).pixel(1, 3).r, 0);
        assert!(!anim.is_settled());
        let bad = json!({"op":"sketch","source":"function draw(t){missing()}"});
        assert!(matches!(anim.apply_value(bad), Reply::Err(_)));
        script.run_to(&mut anim, 4.0).unwrap();
        assert_eq!(anim.frame(8, 8).pixel(4, 3).r, 255);
        assert_eq!(anim.frame(8, 8).pixel(2, 3).r, 0);
        assert_eq!(anim.apply_value(json!({"op":"add","id":"mark","type":"circle","r":1,"x":0,"y":0})), Reply::Ok);
        assert_eq!(anim.frame(8, 8).pixel(4, 3).r, 255);
        assert!(anim.warnings().is_empty());
        assert_eq!(
            anim.apply_value(json!({"op":"scene","nodes":[]})),
            Reply::Ok
        );
        assert!(anim.is_settled());
    }

    #[test]
    fn sketches_draw_square_crisp_pixels_unless_they_ask_for_smooth() {
        let frame = |source: &str| {
            let mut anim = Animator::new(NoAssets);
            let mut script = Script::from_values(vec![json!({"op":"sketch","source":source})]).unwrap();
            script.run_to(&mut anim, 0.0).unwrap();
            anim.frame(64, 32)
        };
        let square = frame("function draw(t){size(32,16);clear('#000');rect(0,0,32,16,'#fff');circle(8,8,3.3,'#f00')}");
        assert_eq!(square.pixel(0, 0).r, 255, "rect corners are square");
        let edge = square.pixel(16, 10);
        assert!(edge.r == 255 || edge.r == 0, "pixel look snaps edges to the palette, got {edge:?}");
        let smooth = frame("function draw(t){look('smooth');size(32,16);clear('#000');rect(0,0,32,16,'#fff')}");
        assert_eq!(smooth.pixel(0, 0).r, 255);
    }

    #[test]
    fn shaded_shape_moves_with_its_highlight_and_shadow() {
        let source = r##"function draw(t) {
            size(64,32); clear("#000");
            circle(16+t,16,12,shade("#ffe9b0","#cc8556","#483650","round"));
        }"##;
        let mut anim = Animator::new(NoAssets);
        let mut script = Script::from_values(vec![json!({"op":"sketch","source":source})]).unwrap();
        script.run_to(&mut anim, 0.0).unwrap();
        let first = anim.frame(64,32);
        let highlight = first.pixel(11,10);
        let shadow = first.pixel(23,22);
        assert!(highlight.r > shadow.r + 100);
        script.run_to(&mut anim, 20.0).unwrap();
        let next = anim.frame(64,32);
        assert_eq!(next.pixel(31,10), highlight);
        assert_eq!(next.pixel(43,22), shadow);
    }

    #[test]
    fn script_errors_after_first_frame_and_runaway_code_reach_the_caller() {
        let mut anim = Animator::new(NoAssets);
        let mut script = Script::from_values(vec![
            json!({"op":"sketch","source":"function draw(t){if(t>1) throw Error('bad frame');}"}),
        ])
        .unwrap();
        script.run_to(&mut anim, 0.0).unwrap();
        assert!(script
            .run_to(&mut anim, 2.0)
            .unwrap_err()
            .to_string()
            .contains("bad frame"));
        let runaway = json!({"op":"sketch","source":"function draw(t){while(true){}}"});
        assert!(matches!(anim.apply_value(runaway), Reply::Err(_)));
    }
}
