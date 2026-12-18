use comfy_core::capabilities::classify;
use comfy_core::types::{NodeDefinitions, WorkflowSource};
use comfy_core::workflows::{as_link, import_workflow, primary_prompt_target};
use serde_json::Value;
use std::path::Path;

#[test]
fn studio_pack_loads_without_editor_conversion() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../server/workflow-pack/workflows");
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap();
        let graph: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let wf = import_workflow(
            &graph,
            name,
            &NodeDefinitions::new(),
            WorkflowSource::Server,
            None,
        )
        .unwrap();
        assert!(wf.original.is_none() && wf.issues.is_empty(), "{name}");
        assert_eq!(serde_json::to_value(&wf.prompt).unwrap(), graph, "{name}");
        assert!(classify(&wf.prompt).blocked.is_none(), "{name}");
        if !name.starts_with("09d-") {
            let (id, key, _) = primary_prompt_target(&wf.prompt).expect(name);
            assert!(
                matches!(
                    wf.prompt[&id].class_type.as_str(),
                    "CLIPTextEncode" | "TextEncodeQwenImage21"
                ),
                "{name}: composer targets {id}.{key}"
            );
            assert!(
                matches!(
                    wf.prompt[&id]
                        ._meta
                        .as_ref()
                        .and_then(|m| m.title.as_deref()),
                    Some("Prompt" | "Positive prompt")
                ),
                "{name}"
            );
        }
        for node in wf.prompt.values() {
            for input in node.inputs.values().filter(|v| v.is_array()) {
                assert!(as_link(input, &wf.prompt).is_some(), "{name}: {input}");
            }
            if node.class_type == "LoadImage" {
                assert!(
                    node.inputs["image"]
                        .as_str()
                        .unwrap()
                        .starts_with("studio-art/"),
                    "{name}"
                );
            }
        }
        count += 1;
    }
    assert_eq!(count, 14);
}
