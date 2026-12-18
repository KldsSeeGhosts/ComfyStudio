import Foundation

// MARK: - Editor graph → API prompt conversion (ports uiToPrompt from src/workflows.ts)

enum EditorGraphConverter {
    struct UiInput {
        var name: String
        var link: JSONValue?
        var widgetName: String?
    }

    struct UiNode {
        var id: String
        var type: String
        var title: String?
        var mode: Int?
        var inputs: [UiInput]
        var widgetsValues: JSONValue?
        /// The saved `widgets_values_named` object, kept only so the converter can
        /// refuse exactness when a named saved value was never mapped into the prompt.
        var widgetsValuesNamed: JSONValue?
    }

    struct UiGraph {
        var nodes: [UiNode]
        var links: [JSONValue]
    }

    static let uiOnly: Set<String> = ["Note", "MarkdownNote", "Reroute", "PrimitiveNode"]
    static let seedModes: Set<String> = ["randomize", "fixed", "increment", "decrement"]
    private static let uuidSubgraphRegex = try? NSRegularExpression(
        pattern: "^[0-9a-f]{8}-[0-9a-f-]{27}$",
        options: [.caseInsensitive]
    )

    /// Shape check mirroring `isEditorGraph` in src/workflows.ts.
    static func isEditorGraph(_ value: JSONValue) -> UiGraph? {
        guard let object = value.objectValue,
              let nodes = object["nodes"]?.arrayValue,
              let links = object["links"]?.arrayValue else { return nil }

        func validId(_ v: JSONValue) -> Bool {
            if case .string(let s) = v { return !s.isEmpty }
            if case .number(let n) = v { return n >= 0 && Int(exactly: n) != nil }
            return false
        }
        func validSlot(_ v: JSONValue) -> Bool {
            if case .number(let n) = v { return n >= 0 && Int(exactly: n) != nil }
            return false
        }

        var parsed: [UiNode] = []
        for nodeValue in nodes {
            guard let node = nodeValue.objectValue,
                  let idValue = node["id"], validId(idValue),
                  let type = node["type"]?.stringValue, !type.isEmpty else { return nil }
            if let title = node["title"], !title.isNull, title.stringValue == nil { return nil }
            var inputs: [UiInput] = []
            if let rawInputs = node["inputs"]?.arrayValue {
                for inputValue in rawInputs {
                    guard let input = inputValue.objectValue, let name = input["name"]?.stringValue else { return nil }
                    let link = input["link"]
                    if let linkValue = link, !linkValue.isNull, !validId(linkValue) { return nil }
                    var widgetName: String?
                    if let widget = input["widget"]?.objectValue {
                        widgetName = widget["name"]?.stringValue ?? name
                    }
                    inputs.append(UiInput(name: name, link: link, widgetName: widgetName))
                }
            }
            let widgets = node["widgets_values"]
            if let widgets, !widgets.isNull, widgets.arrayValue == nil, widgets.objectValue == nil { return nil }
            let id: String
            if let s = idValue.stringValue { id = s } else { id = String(Int(idValue.numberValue ?? 0)) }
            parsed.append(UiNode(
                id: id,
                type: type,
                title: node["title"]?.stringValue,
                mode: node["mode"]?.numberValue.map(Int.init),
                inputs: inputs,
                widgetsValues: widgets,
                widgetsValuesNamed: node["widgets_values_named"]
            ))
        }
        for link in links {
            if let array = link.arrayValue {
                guard array.count >= 6, validId(array[0]), validId(array[1]), validSlot(array[2]),
                      validId(array[3]), validSlot(array[4]) else { return nil }
            } else if let object = link.objectValue {
                guard let id = object["id"], validId(id),
                      let origin = object["origin_id"], validId(origin),
                      let originSlot = object["origin_slot"], validSlot(originSlot),
                      let target = object["target_id"], validId(target),
                      let targetSlot = object["target_slot"], validSlot(targetSlot) else { return nil }
            } else {
                return nil
            }
        }
        return UiGraph(nodes: parsed, links: links)
    }

    /// Converts an editor graph into an API prompt. Issues are user-facing strings.
    static func convert(_ graph: UiGraph, definitions: NodeDefinitions) -> (prompt: Prompt, issues: [String]) {
        var issues: [String] = []
        var prompt: Prompt = [:]

        let nodesById = Dictionary(graph.nodes.map { ($0.id, $0) }, uniquingKeysWith: { _, latest in latest })
        if nodesById.count != graph.nodes.count {
            issues.append("This workflow has duplicate node ids. Export API format instead.")
        }

        func linkIdString(_ value: JSONValue?) -> String {
            guard let value else { return "" }
            if let s = value.stringValue { return s }
            if let n = value.numberValue, let i = Int(exactly: n) { return String(i) }
            return ""
        }

        var linksById: [String: (originId: String, originSlot: Int, targetId: String)] = [:]
        for link in graph.links {
            if let array = link.arrayValue, array.count >= 4 {
                linksById[linkIdString(array[0])] =
                    (linkIdString(array[1]),
                     Int(exactly: array[2].numberValue ?? 0) ?? 0,
                     linkIdString(array[3]))
            } else if let object = link.objectValue {
                linksById[linkIdString(object["id"])] =
                    (linkIdString(object["origin_id"]),
                     Int(exactly: object["origin_slot"]?.numberValue ?? 0) ?? 0,
                     linkIdString(object["target_id"]))
            }
        }

        func resolve(_ initial: String) -> JSONValue? {
            var linkId = initial
            var seen: Set<String> = []
            while true {
                guard let link = linksById[linkId], !seen.contains(linkId) else { return nil }
                seen.insert(linkId)
                guard let source = nodesById[link.originId] else { return nil }
                if source.mode == 2 { return nil }
                if source.type == "PrimitiveNode" {
                    if case .array(let values)? = source.widgetsValues, let first = values.first {
                        return first
                    }
                    return nil
                }
                if source.type == "Reroute" {
                    guard let upstream = source.inputs.first(where: { $0.link != nil })?.link else { return nil }
                    linkId = linkIdString(upstream)
                    continue
                }
                if source.mode == 4 {
                    issues.append("\(source.title ?? source.type) #\(source.id): bypassed nodes need API-format export.")
                    return nil
                }
                return .array([.string(source.id), .number(Double(link.originSlot))])
            }
        }

        for node in graph.nodes {
            if uiOnly.contains(node.type) || node.mode == 2 { continue }
            if node.mode == 4 {
                issues.append("\(node.title ?? node.type) #\(node.id): bypassed nodes need API-format export.")
                continue
            }
            if let regex = Self.uuidSubgraphRegex,
               regex.firstMatch(in: node.type, options: [], range: NSRange(node.type.startIndex..., in: node.type)) != nil {
                issues.append("\(node.title ?? "Subgraph") #\(node.id): export API format to flatten this subgraph safely.")
                continue
            }
            let definition = definitions[node.type]
            var inputs: [String: JSONValue] = [:]
            let widgets = widgetKeys(node, definitions: definitions)

            if let values = node.widgetsValues?.arrayValue {
                var cursor = 0
                for key in widgets {
                    if key == "upload" {
                        if cursor < values.count { cursor += 1 }
                        continue
                    }
                    guard cursor < values.count else {
                        issues.append("\(node.type) #\(node.id): no saved value for \(key).")
                        continue
                    }
                    inputs[key] = values[cursor]
                    cursor += 1
                    if cursor < values.count,
                       key.range(of: "seed", options: .caseInsensitive) != nil,
                       let mode = values[cursor].stringValue,
                       seedModes.contains(mode) {
                        cursor += 1
                    }
                }
                if cursor < values.count && widgets.isEmpty {
                    issues.append("\(node.type) #\(node.id): connect to the server to map its \(values.count) saved widget values.")
                } else if cursor < values.count {
                    issues.append("\(node.type) #\(node.id): widget ordering is ambiguous. Export API format rather than guessing.")
                }
            } else if let values = node.widgetsValues?.objectValue {
                for (key, value) in values {
                    inputs[key] = value
                }
            }

            for input in node.inputs {
                guard let linkValue = input.link, !linkValue.isNull else { continue }
                let linkId = linkIdString(linkValue)
                if let link = linksById[linkId], link.targetId != node.id {
                    issues.append("\(node.type) #\(node.id): \(input.name) has a mismatched link target.")
                    continue
                }
                if let value = resolve(linkId) {
                    inputs[input.name] = value
                } else {
                    issues.append("\(node.type) #\(node.id): could not resolve \(input.name).")
                }
            }

            // A saved named widget value that reached no input was dropped, which
            // happens when its node has no definition to map the positional array
            // and the file carries no positional array either. The positional array
            // stays authoritative where both exist, so a named key already mapped
            // (or the upload control, which is never an API input) is not flagged.
            if let named = node.widgetsValuesNamed, !named.isNull {
                if let namedObject = named.objectValue {
                    for key in namedObject.keys.sorted() where inputs[key] == nil && key != "upload" {
                        issues.append("\(node.type) #\(node.id): saved widget value \(key) could not be mapped. Export API format rather than guessing.")
                    }
                } else {
                    issues.append("\(node.type) #\(node.id): saved named widget values could not be read. Export API format rather than guessing.")
                }
            }

            prompt[node.id] = PromptNode(classType: node.type, inputs: inputs, title: node.title ?? node.type)

            if let required = definition?.input?.required {
                for key in required.keys where inputs[key] == nil {
                    issues.append("\(node.type) #\(node.id): required input \(key) needs API-format export.")
                }
            }
        }

        for (id, node) in prompt {
            for (key, value) in node.inputs {
                if let array = value.arrayValue, array.count == 2,
                   let sourceId = array[0].stringValue, array[1].numberValue != nil,
                   nodesById[sourceId] != nil, prompt[sourceId] == nil {
                    issues.append("\(node.classType) #\(id): \(key) depends on an unsupported node.")
                }
            }
        }
        return (prompt, Array(Set(issues)).sorted())
    }

    /// The widget names, in saved order, that a node's widgets_values array holds.
    /// Positional: the order must match the definition's declared inputs (input_order,
    /// then required keys, then optional keys) — Swift dictionary key order is not stable.
    static func widgetKeys(_ node: UiNode, definitions: NodeDefinitions) -> [String] {
        let definition = definitions[node.type]
        let declared = PromptTransform.declaredInputs(definition)
        let widgetInputs = node.inputs.filter { $0.widgetName != nil }
        if !widgetInputs.isEmpty {
            return widgetInputs.map { $0.widgetName ?? $0.name }
        }
        var ordered: [String] = []
        ordered.append(contentsOf: definition?.inputOrder?["required"] ?? [])
        ordered.append(contentsOf: definition?.inputOrder?["optional"] ?? [])
        if ordered.isEmpty {
            if let required = definition?.input?.required { ordered.append(contentsOf: required.keys) }
            if let optional = definition?.input?.optional { ordered.append(contentsOf: optional.keys) }
        }
        return ordered.filter { key in
            guard let entry = declared[key], let type = entry["type"] else { return false }
            if type.arrayValue != nil { return true }
            guard let typeName = type.stringValue else { return false }
            return ["INT", "FLOAT", "STRING", "BOOLEAN"].contains(typeName)
        }
    }
}
