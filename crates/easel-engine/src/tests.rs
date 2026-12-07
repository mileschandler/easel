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

#[test]
fn graph_places_a_diamond_in_dependency_order_and_preserves_edges() {
    let source = r##"{"layout":"graph","nodes":["sink",{"id":"b","label":"the longer branch","fill":"#abcabc"},"root","c"],
        "edges":[["root","b"],["root","c"],["b","sink"],{"from":"c","to":"sink","label":"result","dash":[4,2]}]}"##;
    let scene = &expand(source)[0];
    assert_eq!(scene, &expand(source)[0]);
    assert!(scene.get("layout").is_none());
    let xy = |id: &str, k: &str| node(scene,id)[k].as_f64().unwrap();
    for middle in ["b","c"] {
        assert!(xy("root","x") + xy("root","w") < xy(middle,"x"));
        assert!(xy(middle,"x") + xy(middle,"w") < xy("sink","x"));
    }
    assert!(xy("b","y") + xy("b","h") < xy("c","y") || xy("c","y") + xy("c","h") < xy("b","y"));
    assert!(xy("b","w") > xy("c","w"));
    assert_eq!(node(scene,"root")["label"],"root");
    assert_eq!(node(scene,"b")["fill"],"#abcabc");
    assert_eq!(scene["edges"],serde_json::from_str::<Value>(source).unwrap()["edges"]);
}

#[test]
fn graph_packs_cycles_and_isolated_nodes_inside_the_canvas() {
    let source = r#"{"layout":{"type":"graph","direction":"down"},"canvas":[160,120],
        "defs":{"box":{"type":"rect","w":160,"h":50}},
        "nodes":[{"use":"box","id":"a"},"b","c","d","e","f"],
        "edges":[["a","b"],["b","c"],["c","a"],["d","e"]]}"#;
    let scene = &expand(source)[0];
    let boxes: Vec<_> = scene["nodes"].as_array().unwrap().iter().map(|n| {
        let val = |k: &str| n[k].as_f64().unwrap();
        (val("x"), val("y"), val("w"), val("h"))
    }).collect();
    let (width,height) = (scene["canvas"][0].as_f64().unwrap(), scene["canvas"][1].as_f64().unwrap());
    assert!(boxes[0].1 + boxes[0].3 < boxes[1].1 && boxes[1].1 + boxes[1].3 < boxes[2].1);
    assert_eq!(boxes[0].2, 160.0);
    // The straight return edge from c to a clears b.
    assert!(boxes[1].0 > boxes[0].0 + boxes[0].2 / 2.0);
    for (i, &(x,y,w,h)) in boxes.iter().enumerate() {
        assert!(x >= 0.0 && y >= 0.0 && x+w <= width && y+h <= height);
        for &(a,b,c,d) in &boxes[..i] {
            assert!(x+w<=a || a+c<=x || y+h<=b || b+d<=y);
        }
    }
}

#[test]
fn graph_orders_parallel_branches_to_avoid_a_crossing() {
    let scene = &expand(r#"{"layout":"graph","nodes":["root","a","b","z","y"],
      "edges":[["root","a"],["root","b"],["a","y"],["b","z"]]}"#)[0];
    let y = |id: &str| node(scene,id)["y"].as_f64().unwrap();
    assert_eq!(y("a") < y("b"), y("y") < y("z"));
}

#[test]
fn graph_reports_invalid_topology() {
    for (source, expected) in [
        (r#"{"layout":"graph","nodes":["a","a"]}"#, "duplicate graph node"),
        (r#"{"layout":"graph","nodes":["a"],"edges":[["a","absent"]]}"#, "absent"),
        (r#"{"layout":"graph","nodes":["a"],"edges":[["a","a"]]}"#, "two different nodes"),
        (r#"{"layout":"graph","nodes":["a","b"],"edges":[["a","b"],["a","b"]]}"#, "duplicate graph edge"),
    ] {
        assert!(Engine::new().expand_script(source).unwrap_err().contains(expected));
    }
}

#[test]
fn rejected_graph_keeps_previous_live_anchors() {
    let mut engine = Engine::new();
    engine.expand(json!({"layout":"graph","nodes":["broker"]}), Some(1.0)).unwrap();
    let bad = json!({"layout":"graph","nodes":["broker"],"edges":[["broker","absent"]]});
    assert!(engine.expand(bad, Some(2.0)).is_err());
    let pinned = json!({"op":"add","id":"light","type":"circle","r":4,"at":"@broker.top"});
    assert!(engine.expand(pinned, Some(3.0)).is_ok());
}

#[test]
fn placing_a_graph_line_translates_its_far_endpoint() {
    let scene = &expand(r#"{"layout":"graph","nodes":["a",{"id":"line","type":"line","x":20,"y":40,"x2":5,"y2":70}],"edges":[["a","line"]]}"#)[0];
    let line = node(scene, "line");
    let n = |key: &str| line[key].as_f64().unwrap();
    assert_eq!((n("x2") - n("x"), n("y2") - n("y")), (-15.0, 30.0));
}

#[test]
fn placing_a_horizontal_graph_line_preserves_its_animation() {
    let scene = &expand(r#"{"layout":"graph","nodes":["a",{"id":"line","type":"line","x":5,"y":30,"x2":{"keys":[[0,25],[1,45]]},"y2":30}],"edges":[["a","line"]]}"#)[0];
    let line = node(scene, "line");
    let start = line["x"].as_f64().unwrap();
    assert_eq!(line["y"], line["y2"]);
    assert_eq!(line["x2"]["keys"][0][1].as_f64().unwrap()-start, 20.0);
    assert_eq!(line["x2"]["keys"][1][1].as_f64().unwrap()-start, 40.0);
}
