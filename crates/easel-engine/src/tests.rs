use super::*;

fn expand(text: &str) -> Vec<Value> {
    Engine::new().expand_script(text).unwrap_or_else(|e| panic!("{e}"))
}

fn node<'a>(scene: &'a Value, id: &str) -> &'a Value {
    fn find<'a>(list: &'a Value, id: &str) -> Option<&'a Value> {
        list.as_array()?.iter().find_map(|n| if n["id"] == id { Some(n) } else { find(&n["children"], id) })
    }
    find(&scene["nodes"], id).unwrap_or_else(|| panic!("no node {id} in {scene}"))
}

#[test]
fn lets_defs_and_copies() {
    let out = expand(
        r##"{"let":{"dim":"#2a3142"},
            "defs":{"box":{"args":{"label":null,"w":100},"type":"rect","w":"$w","h":50,"stroke":"$dim","label":"$label"}},
            "nodes":[{"use":"box","id":"c#","copies":2,"label":"browser $#","x":10,"y":20},{"use":"box","id":"big","w":300,"x":0,"y":0}]}"##,
    );
    let s = &out[0];
    assert_eq!(node(s, "c1")["label"], "browser 1");
    assert_eq!(node(s, "c2")["stroke"], "#2a3142");
    assert_eq!(node(s, "big")["w"], 300);
    assert!(node(s, "big").get("label").is_none(), "null args drop the prop");
}

#[test]
fn row_layout_centres_and_pins() {
    let out = expand(
        r#"{"canvas":[400,200],"nodes":[
            {"id":"world","layout":"row","gap":20,"children":[
              {"id":"a","type":"rect","w":100,"h":50},{"id":"b","type":"circle","r":25}]},
            {"id":"t","type":"text","text":"hi","at":"@a.top","dy":-10}]}"#,
    );
    let s = &out[0];
    // 100 + 20 + 50 = 170 wide, centred in 400: starts at 115; rows centred in 200 tall
    assert_eq!((node(s, "a")["x"].as_f64(), node(s, "a")["y"].as_f64()), (Some(115.0), Some(75.0)));
    assert_eq!((node(s, "b")["x"].as_f64(), node(s, "b")["y"].as_f64()), (Some(260.0), Some(100.0)));
    assert_eq!((node(s, "t")["x"].as_f64(), node(s, "t")["y"].as_f64()), (Some(165.0), Some(65.0)));
    assert_eq!(node(s, "t")["align"], "center");
}

#[test]
fn story_times_steps() {
    let out = expand(
        r#"{"view":[400,225],"canvas":[800,450],"nodes":[
            {"id":"a","type":"rect","x":100,"y":100,"w":50,"h":50},{"id":"b","type":"rect","x":600,"y":100,"w":50,"h":50},
            {"id":"cap","type":"text","text":"","screen":true,"x":10,"y":210,"chars":{"keys":[[0,0],[1,1]]}}],
            "links":[{"from":"a","to":"b"}]}
           {"op":"story","text_to":"cap","beats":[
            {"focus":["a","b"],"text":"one","steps":[
              {"travel":{"type":"circle","r":4},"along":"a>b","for":2},
              {"set":"b","fill":"good"},
              {"set":"a","fill":"bad","with":"prev","start":"+0.5"}]}]}"#,
    );
    let ops: Vec<(f64, &str, &str)> = out.iter().map(|o| (o["at"].as_f64().unwrap(), o["op"].as_str().unwrap(), o["id"].as_str().unwrap_or(""))).collect();
    assert_eq!(ops[0].1, "scene");
    assert!(ops.contains(&(0.0, "animate", CAM)));
    assert!(ops.contains(&(0.0, "patch", "cap")));
    assert!(ops.contains(&(1.6, "add", "_t1")));
    assert!(ops.contains(&(3.6, "patch", "b")));
    assert!(ops.contains(&(4.1, "patch", "a")));
    let cap = out.iter().find(|o| o["id"] == "cap").unwrap();
    assert!(cap.get("chars").is_some(), "typing restarts with new text");
    let s = &out[0];
    assert_eq!(node(s, "a>b")["d"], "M150 125 C375 125 375 125 600 125");
    let t = out.iter().find(|o| o["id"] == "_t1").unwrap();
    assert_eq!(t["follow"]["path"], "M150 125 C375 125 375 125 600 125");
    assert_eq!(t["parent"], CAM);
}

#[test]
fn helpful_errors() {
    let e = Engine::new().expand_script(r#"{"nodes":[{"id":"a","type":"rect","fill":"$nope"}]}"#).unwrap_err();
    assert!(e.contains("$nope"), "{e}");
    let e = Engine::new().expand_script(r#"{"nodes":[{"use":"boxx"}]}"#).unwrap_err();
    assert!(e.contains("no def named \"boxx\""), "{e}");
    let e = Engine::new().expand_script(r#"{"nodes":[{"id":"t","type":"text","text":"x","at":"@ghost"}]}"#).unwrap_err();
    assert!(e.contains("@ghost"), "{e}");
}
