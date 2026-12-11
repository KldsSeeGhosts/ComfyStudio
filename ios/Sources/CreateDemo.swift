#if DEBUG
import SwiftUI
import UIKit

// MARK: - Offline Create demo (debug builds only)

/// Launch a debug build with `-SimComfyDemo YES` (or `SIMCTL_CHILD_SIM_COMFY_DEMO=1`) to
/// see Create with made-up workflows, takes and LoRAs and no server. Workflow files come from
/// memory through a URL protocol stub; nothing leaves the device and nothing is submitted.
enum CreateDemo {
    static var enabled: Bool {
        UserDefaults.standard.bool(forKey: "SimComfyDemo")
            || ProcessInfo.processInfo.environment["SIM_COMFY_DEMO"] == "1"
    }

    /// `-SimComfyDemoEdited YES` starts with an edited draft.
    static var startsEdited: Bool { UserDefaults.standard.bool(forKey: "SimComfyDemoEdited") }

    static let workflows = [
        "Anime portrait",
        "Anima Turbo with refiner and 2x upscale pass for very tall character sheets",
        "Landscape SDXL",
        "Sketch to color (no prompt)",
        "Anima Aesthetic portrait",
        "Krea manga sketch",
    ]

    /// `-SimComfyDemoWorkflow "<name>"` opens that demo workflow instead of the first.
    static var startWorkflow: String {
        let name = UserDefaults.standard.string(forKey: "SimComfyDemoWorkflow") ?? ""
        return workflows.contains(name) ? name : workflows[0]
    }

    @MainActor
    static func makeModel() -> StudioModel {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [DemoURLProtocol.self]
        configuration.urlCache = nil
        let model = StudioModel()
        model.serverURL = "http://127.0.0.1:9"
        model.client = try? ComfyClient(server: model.serverURL, session: URLSession(configuration: configuration))
        model.connection = .connected
        model.workflowList = workflows
        if model.quickPins.isEmpty { model.quickPins = [workflows[0], workflows[2]] }
        if let definitionsValue = try? JSONDecoder().decode(JSONValue.self, from: Data(definitionsJSON.utf8)) {
            model.definitions = NodeDefinition.parseDefinitions(definitionsValue).definitions
        }
        let art = artwork(seed: 0)
        model.latestImage = art
        model.results = takes()
        Task { @MainActor in
            await model.loadWorkflow(name: startWorkflow)
            if startsEdited, let prompt = ComposerPrompt.main(model.controls) {
                model.setValue(control: prompt, value: .string("masterpiece, best quality, @sl0p, 1girl, silver hair, rain-soaked neon street, looking back"))
                if let strength = model.controls.first(where: { $0.nodeId == "10" && $0.key == "strength_model" }) {
                    model.setValue(control: strength, value: .number(0.65))
                }
            }
        }
        return model
    }

    /// A few made-up takes with their pictures in the image cache, so History has thumbnails.
    private static func takes() -> [ResultItem] {
        (0..<6).map { index in
            let id = "demo-take-\(index)"
            if let data = artwork(seed: index).pngData() { ResultImageCache.shared.store(data, for: id) }
            return ResultItem(
                id: id, promptId: "demo-\(index)", nodeId: "9",
                asset: Asset(filename: "demo_\(index).png", subfolder: "", type: "output"),
                title: "demo_\(index).png", workflow: workflows[index % 3],
                created: Date().addingTimeInterval(Double(-index) * 1_800),
                duration: 9, media: "image", byStudio: true, prompt: [:])
        }
    }

    /// Soft abstract artwork in the portrait shape the demo workflow makes.
    static func artwork(seed: Int) -> UIImage {
        let size = CGSize(width: 832 / 2, height: 1216 / 2)
        let palettes: [[UIColor]] = [
            [.systemIndigo, .systemPink, .systemOrange],
            [.systemTeal, .systemBlue, .systemPurple],
            [.systemGreen, .systemMint, .systemYellow],
        ]
        let colors = palettes[seed % palettes.count]
        return UIGraphicsImageRenderer(size: size).image { context in
            let cg = context.cgContext
            let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(),
                                      colors: colors.map(\.cgColor) as CFArray, locations: [0, 0.55, 1])!
            cg.drawLinearGradient(gradient, start: .zero, end: CGPoint(x: size.width, y: size.height), options: [])
            for ring in 0..<5 {
                let radius = CGFloat(60 + ring * 38 + seed * 7)
                let center = CGPoint(x: size.width * 0.62, y: size.height * 0.38)
                cg.setStrokeColor(UIColor.white.withAlphaComponent(0.16).cgColor)
                cg.setLineWidth(10)
                cg.strokeEllipse(in: CGRect(x: center.x - radius, y: center.y - radius, width: radius * 2, height: radius * 2))
            }
        }
    }

    fileprivate static func file(named name: String) -> String? {
        switch name {
        case workflows[0]: portraitJSON
        case workflows[1]: turboJSON
        case workflows[2]: landscapeJSON
        case workflows[3]: noPromptJSON
        case workflows[4]: aestheticJSON
        case workflows[5]: kreaJSON
        default: nil
        }
    }

    private static let portraitJSON = #"""
    {"1":{"class_type":"CheckpointLoaderSimple","inputs":{"ckpt_name":"illustrious/waiIllustriousSDXL_v150.safetensors"}},
     "10":{"class_type":"LoraLoader","inputs":{"model":["1",0],"clip":["1",1],"lora_name":"style/bunnyslop_style_v2.safetensors","strength_model":0.8,"strength_clip":0.8}},
     "11":{"class_type":"LoraLoader","inputs":{"model":["10",0],"clip":["10",1],"lora_name":"lighting/soft_rim_light.safetensors","strength_model":0.55,"strength_clip":0.55}},
     "3":{"class_type":"CLIPTextEncode","inputs":{"text":"masterpiece, best quality, @sl0p, 1girl, silver hair, city lights at dusk","clip":["11",1]}},
     "6":{"class_type":"CLIPTextEncode","inputs":{"text":"lowres, bad anatomy, watermark","clip":["11",1]}},
     "4":{"class_type":"EmptyLatentImage","inputs":{"width":832,"height":1216,"batch_size":1}},
     "5":{"class_type":"KSampler","inputs":{"seed":42,"steps":28,"cfg":5,"sampler_name":"euler_ancestral","scheduler":"normal","denoise":1,"model":["11",0],"positive":["3",0],"negative":["6",0],"latent_image":["4",0]},"_meta":{"title":"Base pass"}},
     "12":{"class_type":"KSampler","inputs":{"seed":42,"steps":14,"cfg":4.5,"sampler_name":"dpmpp_2m","scheduler":"karras","denoise":0.35,"model":["11",0],"positive":["3",0],"negative":["6",0],"latent_image":["5",0]},"_meta":{"title":"Detail pass"}},
     "13":{"class_type":"VAELoader","inputs":{"vae_name":"sdxl_vae.safetensors"}},
     "8":{"class_type":"VAEDecode","inputs":{"samples":["12",0],"vae":["13",0]}},
     "9":{"class_type":"SaveImage","inputs":{"filename_prefix":"portrait","images":["8",0]}}}
    """#

    private static let turboJSON = #"""
    {"1":{"class_type":"UNETLoader","inputs":{"unet_name":"anima/anima_turbo_v1.safetensors","weight_dtype":"default"}},
     "2":{"class_type":"CLIPLoader","inputs":{"clip_name":"qwen_3_06b_base.safetensors","type":"stable_diffusion"}},
     "3":{"class_type":"CLIPTextEncode","inputs":{"text":"masterpiece, character sheet, full body","clip":["2",0]}},
     "4":{"class_type":"EmptyLatentImage","inputs":{"width":768,"height":1344,"batch_size":1}},
     "5":{"class_type":"KSampler","inputs":{"seed":7,"steps":8,"cfg":1,"sampler_name":"euler","scheduler":"simple","denoise":1,"model":["1",0],"positive":["3",0],"negative":["3",0],"latent_image":["4",0]}},
     "9":{"class_type":"SaveImage","inputs":{"filename_prefix":"turbo","images":["5",0]}}}
    """#

    private static let landscapeJSON = #"""
    {"1":{"class_type":"CheckpointLoaderSimple","inputs":{"ckpt_name":"sdxl/juggernautXL_v9.safetensors"}},
     "3":{"class_type":"CLIPTextEncode","inputs":{"text":"wide valley at golden hour","clip":["1",1]}},
     "6":{"class_type":"CLIPTextEncode","inputs":{"text":"blurry","clip":["1",1]}},
     "4":{"class_type":"EmptyLatentImage","inputs":{"width":1344,"height":768,"batch_size":1}},
     "5":{"class_type":"KSampler","inputs":{"seed":3,"steps":30,"cfg":6,"sampler_name":"dpmpp_2m","scheduler":"karras","denoise":1,"model":["1",0],"positive":["3",0],"negative":["6",0],"latent_image":["4",0]}},
     "9":{"class_type":"SaveImage","inputs":{"filename_prefix":"land","images":["5",0]}}}
    """#

    private static let noPromptJSON = #"""
    {"1":{"class_type":"CheckpointLoaderSimple","inputs":{"ckpt_name":"sdxl/juggernautXL_v9.safetensors"}},
     "2":{"class_type":"LoadImage","inputs":{"image":"sketch.png"}},
     "3":{"class_type":"ConditioningZeroOut","inputs":{"conditioning":["1",1]}},
     "4":{"class_type":"VAEEncode","inputs":{"pixels":["2",0],"vae":["1",2]}},
     "5":{"class_type":"KSampler","inputs":{"seed":5,"steps":20,"cfg":3,"sampler_name":"euler","scheduler":"normal","denoise":0.6,"model":["1",0],"positive":["3",0],"negative":["3",0],"latent_image":["4",0]}},
     "9":{"class_type":"SaveImage","inputs":{"filename_prefix":"sketch","images":["5",0]}}}
    """#

    /// Matches the Anima Aesthetic preset: one res_multistep pass through CFGOverride.
    private static let aestheticJSON = #"""
    {"1":{"class_type":"CheckpointLoaderSimple","inputs":{"ckpt_name":"anima/anima_aestheticv11.safetensors"}},
     "2":{"class_type":"CFGOverride","inputs":{"model":["1",0],"cfg":1,"start_percent":0.7,"end_percent":1}},
     "3":{"class_type":"CLIPTextEncode","inputs":{"text":"masterpiece, best quality, 1girl, silver hair, rainy window, soft light","clip":["1",1]}},
     "6":{"class_type":"CLIPTextEncode","inputs":{"text":"lowres, bad anatomy, watermark","clip":["1",1]}},
     "4":{"class_type":"EmptyLatentImage","inputs":{"width":832,"height":1216,"batch_size":1}},
     "5":{"class_type":"KSampler","inputs":{"seed":21,"steps":28,"cfg":4,"sampler_name":"res_multistep","scheduler":"simple","denoise":1,"model":["2",0],"positive":["3",0],"negative":["6",0],"latent_image":["4",0]}},
     "8":{"class_type":"VAEDecode","inputs":{"samples":["5",0],"vae":["1",2]}},
     "9":{"class_type":"SaveImage","inputs":{"filename_prefix":"aesthetic","images":["8",0]}}}
    """#

    /// Matches the Krea manga preset: Manga then SDA LoRA, two chained advanced
    /// passes and a model upscale before the save.
    private static let kreaJSON = #"""
    {"1":{"class_type":"UNETLoader","inputs":{"unet_name":"krea/sick_ollie_krea2_mxfp8.safetensors","weight_dtype":"default"}},
     "2":{"class_type":"CLIPLoader","inputs":{"clip_name":"qwen_3_06b_base.safetensors","type":"stable_diffusion"}},
     "20":{"class_type":"VAELoader","inputs":{"vae_name":"ae.safetensors"}},
     "10":{"class_type":"LoraLoaderModelOnly","inputs":{"model":["1",0],"lora_name":"style/anime-sketch-style-krea-krea-2-base-epoch-11.safetensors","strength_model":0.3},"_meta":{"title":"Manga"}},
     "11":{"class_type":"LoraLoaderModelOnly","inputs":{"model":["10",0],"lora_name":"krea2_turbo_sda_v1.0_comfy.safetensors","strength_model":1},"_meta":{"title":"SDA"}},
     "3":{"class_type":"CLIPTextEncode","inputs":{"text":"manga panel, 1girl, ink lines, screentone","clip":["2",0]}},
     "6":{"class_type":"CLIPTextEncode","inputs":{"text":"","clip":["2",0]}},
     "4":{"class_type":"EmptyLatentImage","inputs":{"width":896,"height":1152,"batch_size":1}},
     "5":{"class_type":"KSamplerAdvanced","inputs":{"model":["11",0],"add_noise":"enable","noise_seed":11,"steps":8,"cfg":1,"sampler_name":"euler","scheduler":"beta","positive":["3",0],"negative":["6",0],"latent_image":["4",0],"start_at_step":0,"end_at_step":2,"return_with_leftover_noise":"enable"},"_meta":{"title":"Lead pass"}},
     "12":{"class_type":"KSamplerAdvanced","inputs":{"model":["10",0],"add_noise":"disable","noise_seed":11,"steps":8,"cfg":1,"sampler_name":"euler","scheduler":"beta","positive":["3",0],"negative":["6",0],"latent_image":["5",0],"start_at_step":2,"end_at_step":10000,"return_with_leftover_noise":"disable"},"_meta":{"title":"Finish pass"}},
     "8":{"class_type":"VAEDecode","inputs":{"samples":["12",0],"vae":["20",0]}},
     "13":{"class_type":"UpscaleModelLoader","inputs":{"model_name":"4x-AnimeSharp.pth"}},
     "14":{"class_type":"ImageUpscaleWithModel","inputs":{"upscale_model":["13",0],"image":["8",0]}},
     "9":{"class_type":"SaveImage","inputs":{"filename_prefix":"krea","images":["14",0]}}}
    """#

    private static let definitionsJSON = #"""
    {"CheckpointLoaderSimple":{"input":{"required":{"ckpt_name":[["illustrious/waiIllustriousSDXL_v150.safetensors","anima/anima_aestheticv11.safetensors","illustrious/noobaiXL_eps_v11.safetensors","sdxl/juggernautXL_v9.safetensors","pony/ponyDiffusionV6XL.safetensors"]]}}},
     "UNETLoader":{"input":{"required":{"unet_name":[["anima/anima_turbo_v1.safetensors","anima/anima_base.safetensors","krea/sick_ollie_krea2_mxfp8.safetensors"]],"weight_dtype":[["default","fp8_e4m3fn"]]}}},
     "CLIPLoader":{"input":{"required":{"clip_name":[["qwen_3_06b_base.safetensors","t5xxl_fp16.safetensors"]],"type":[["stable_diffusion","flux"]]}}},
     "VAELoader":{"input":{"required":{"vae_name":[["sdxl_vae.safetensors","ae.safetensors"]]}}},
     "LoraLoader":{"input":{"required":{"lora_name":[["style/bunnyslop_style_v2.safetensors","lighting/soft_rim_light.safetensors","detail/add_detail_xl.safetensors"]],"strength_model":["FLOAT",{"default":1,"min":-10,"max":10,"step":0.01}],"strength_clip":["FLOAT",{"default":1,"min":-10,"max":10,"step":0.01}]}}},
     "KSampler":{"input":{"required":{"seed":["INT",{"default":0,"min":0,"max":18446744073709551615}],"steps":["INT",{"default":20,"min":1,"max":10000}],"cfg":["FLOAT",{"default":8,"min":0,"max":100,"step":0.1}],"sampler_name":[["euler","euler_ancestral","dpmpp_2m","dpmpp_2m_sde","res_multistep","er_sde"]],"scheduler":[["normal","karras","simple","sgm_uniform","beta"]],"denoise":["FLOAT",{"default":1,"min":0,"max":1,"step":0.01}]}}},
     "LoraLoaderModelOnly":{"input":{"required":{"lora_name":[["style/anime-sketch-style-krea-krea-2-base-epoch-11.safetensors","krea2_turbo_sda_v1.0_comfy.safetensors"]],"strength_model":["FLOAT",{"default":1,"min":-10,"max":10,"step":0.01}]}}},
     "EmptyLatentImage":{"input":{"required":{"width":["INT",{"default":1024,"min":16,"max":16384,"step":8}],"height":["INT",{"default":1024,"min":16,"max":16384,"step":8}],"batch_size":["INT",{"default":1,"min":1,"max":4096}]}}}}
    """#
}

/// Serves the demo workflow files from memory and refuses everything else.
private final class DemoURLProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let url = request.url else { return }
        let path = url.path.removingPercentEncoding ?? url.path
        let name = path.hasPrefix("/userdata/workflows/") && path.hasSuffix(".json")
            ? String(path.dropFirst("/userdata/workflows/".count).dropLast(".json".count))
            : nil
        let body = name.flatMap(CreateDemo.file(named:))
        let status = body == nil ? 503 : 200
        let payload = body ?? #"{"error":"Demo mode has no server"}"#
        if let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil,
                                          headerFields: ["Content-Type": "application/json"]) {
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        }
        client?.urlProtocol(self, didLoad: Data(payload.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}
#endif
