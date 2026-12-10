import UIKit
import ImageIO

/// In-memory decoded images and original bytes, so lists and the viewer do not refetch.
final class ResultImageCache: @unchecked Sendable {
    static let shared = ResultImageCache()
    private let images = NSCache<NSString, UIImage>()
    private let originals = NSCache<NSString, NSData>()

    private init() {
        images.totalCostLimit = 96 * 1024 * 1024
        originals.totalCostLimit = 160 * 1024 * 1024
    }

    func image(for key: String) -> UIImage? { images.object(forKey: key as NSString) }

    func store(_ image: UIImage, for key: String) {
        let cost = Int(image.size.width * image.size.height * image.scale * image.scale * 4)
        images.setObject(image, forKey: key as NSString, cost: cost)
    }

    func data(for key: String) -> Data? { originals.object(forKey: key as NSString) as Data? }

    func store(_ data: Data, for key: String) {
        originals.setObject(data as NSData, forKey: key as NSString, cost: data.count)
    }

    /// NSCache cannot enumerate, so removal covers the original and the sizes the app uses.
    func remove(prefix id: String) {
        originals.removeObject(forKey: id as NSString)
        for size in [120, 240, 320, 480, 2048, 4096] {
            images.removeObject(forKey: "\(id)@\(size)" as NSString)
        }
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
