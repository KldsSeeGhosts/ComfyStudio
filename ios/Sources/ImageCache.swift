import UIKit
import ImageIO

/// In-memory decoded images and original bytes, so lists and the viewer do not refetch.
final class ResultImageCache: @unchecked Sendable {
    static let shared = ResultImageCache()
    private let images = NSCache<NSString, UIImage>()
    private let originals = NSCache<NSString, NSData>()
    private let lock = NSLock()
    /// Tracks every cached thumbnail key under its result id prefix so `remove(prefix:)`
    /// evicts every size regardless of which `maxPixel` a view requested.
    private var keysByPrefix: [String: Set<String>] = [:]
    private var memoryObserver: NSObjectProtocol?

    private init() {
        images.totalCostLimit = 96 * 1024 * 1024
        originals.totalCostLimit = 160 * 1024 * 1024
        memoryObserver = NotificationCenter.default.addObserver(
            forName: UIApplication.didReceiveMemoryWarningNotification,
            object: nil,
            queue: nil
        ) { [weak self] _ in
            self?.removeAll()
        }
    }

    func image(for key: String) -> UIImage? { images.object(forKey: key as NSString) }

    func store(_ image: UIImage, for key: String) {
        let cost = Int(image.size.width * image.size.height * image.scale * image.scale * 4)
        images.setObject(image, forKey: key as NSString, cost: cost)
        let prefix = key.lastIndex(of: "@").map { String(key[..<$0]) } ?? key
        lock.lock()
        keysByPrefix[prefix, default: []].insert(key)
        lock.unlock()
    }

    func data(for key: String) -> Data? { originals.object(forKey: key as NSString) as Data? }

    func store(_ data: Data, for key: String) {
        originals.setObject(data as NSData, forKey: key as NSString, cost: data.count)
    }

    /// Evicts the original and every decoded thumbnail size stored for `id`.
    func remove(prefix id: String) {
        originals.removeObject(forKey: id as NSString)
        lock.lock()
        let tracked = keysByPrefix.removeValue(forKey: id) ?? []
        lock.unlock()
        images.removeObject(forKey: id as NSString)
        for key in tracked {
            images.removeObject(forKey: key as NSString)
        }
    }

    func removeAll() {
        images.removeAllObjects()
        originals.removeAllObjects()
        lock.lock()
        keysByPrefix.removeAll()
        lock.unlock()
    }
}

enum ImageDecoding {
    /// Decodes at most `maxPixel` on the longest edge without inflating the full image first.
    static func downsample(_ data: Data, maxPixel: CGFloat) -> UIImage? {
        let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
        guard let source = CGImageSourceCreateWithData(data as CFData, sourceOptions) else { return nil }
        let options = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixel,
        ] as CFDictionary
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options) else { return nil }
        return UIImage(cgImage: image)
    }
}
