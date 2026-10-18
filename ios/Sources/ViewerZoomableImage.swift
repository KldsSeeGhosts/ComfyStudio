import SwiftUI
import UIKit

// MARK: - Zoomable image (design spec section 4.5)

/// Pinch, pan and double-tap zoom for one image, backed by `UIScrollView` for real physics.
/// Scale 1 is aspect-fit, the ceiling is 8x, and content stays centered while zoomed out.
struct ViewerZoomableImage: UIViewRepresentable {
    /// The result on screen. A new id means a new image, so the zoom resets.
    var id: String
    var image: UIImage
    @Binding var zoomed: Bool
    var onToggleChrome: () -> Void

    final class Coordinator {
        var zoomed: Binding<Bool>?
        var onToggleChrome: (() -> Void)?
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> ViewerZoomScrollView {
        let view = ViewerZoomScrollView()
        let coordinator = context.coordinator
        view.onZoomChange = { value in
            if coordinator.zoomed?.wrappedValue != value {
                coordinator.zoomed?.wrappedValue = value
            }
        }
        view.onSingleTap = { coordinator.onToggleChrome?() }
        view.display(image, id: id, animated: false)
        return view
    }

    func updateUIView(_ view: ViewerZoomScrollView, context: Context) {
        context.coordinator.zoomed = $zoomed
        context.coordinator.onToggleChrome = onToggleChrome
        view.display(image, id: id, animated: true)
    }
}

/// The scroll view behind `ViewerZoomableImage`: pure black, trilinear filtering, centered.
final class ViewerZoomScrollView: UIScrollView, UIScrollViewDelegate {
    var onZoomChange: ((Bool) -> Void)?
    var onSingleTap: (() -> Void)?

    private let imageView = UIImageView()
    private var contentId: String?
    private static let maxScale: CGFloat = 8
    private static let doubleTapScale: CGFloat = 3

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .black
        delegate = self
        contentInsetAdjustmentBehavior = .never
        showsVerticalScrollIndicator = false
        showsHorizontalScrollIndicator = false
        // No rubber-band at fit: while the page is not zoomed, the paging scroll view around
        // this one owns the drag.
        bounces = false
        bouncesZoom = true
        decelerationRate = .fast
        minimumZoomScale = 1
        maximumZoomScale = Self.maxScale
        imageView.contentMode = .scaleAspectFit
        imageView.layer.magnificationFilter = .trilinear
        imageView.layer.minificationFilter = .trilinear
        addSubview(imageView)

        let doubleTap = UITapGestureRecognizer(target: self, action: #selector(zoomAtTap))
        doubleTap.numberOfTapsRequired = 2
        addGestureRecognizer(doubleTap)

        let singleTap = UITapGestureRecognizer(target: self, action: #selector(handleSingleTap))
        singleTap.require(toFail: doubleTap)
        addGestureRecognizer(singleTap)
    }

    required init?(coder: NSCoder) {
        fatalError("ViewerZoomScrollView is created in code only.")
    }

    /// Shows `image`, cross-dissolving over 200ms unless the result itself changed.
    func display(_ image: UIImage, id: String, animated: Bool) {
        let isNewResult = id != contentId
        contentId = id
        let changed = imageView.image !== image
        if isNewResult || imageView.image == nil {
            zoomScale = minimumZoomScale
        }
        guard changed else { return }
        if animated, !isNewResult, imageView.image != nil {
            UIView.transition(with: imageView, duration: 0.2, options: [.transitionCrossDissolve, .allowUserInteraction]) {
                self.imageView.image = image
            }
        } else {
            imageView.image = image
        }
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let image = imageView.image, bounds.width > 0, bounds.height > 0 else { return }
        if zoomScale <= minimumZoomScale + 0.001 {
            let size = Self.fitSize(image.size, in: bounds.size)
            if imageView.frame != CGRect(origin: .zero, size: size) {
                imageView.frame = CGRect(origin: .zero, size: size)
                contentSize = size
            }
        }
        centerContent()
    }

    // MARK: UIScrollViewDelegate

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { imageView }

    func scrollViewDidZoom(_ scrollView: UIScrollView) {
        let isZoomed = zoomScale > minimumZoomScale + 0.01
        bounces = isZoomed
        centerContent()
        onZoomChange?(isZoomed)
    }

    // MARK: Layout

    private func centerContent() {
        let horizontal = max(0, (bounds.width - contentSize.width) / 2)
        let vertical = max(0, (bounds.height - contentSize.height) / 2)
        let insets = UIEdgeInsets(top: vertical, left: horizontal, bottom: vertical, right: horizontal)
        if contentInset != insets { contentInset = insets }
    }

    private static func fitSize(_ imageSize: CGSize, in bounds: CGSize) -> CGSize {
        guard imageSize.width > 0, imageSize.height > 0 else { return bounds }
        let scale = min(bounds.width / imageSize.width, bounds.height / imageSize.height)
        return CGSize(width: (imageSize.width * scale).rounded(.down), height: (imageSize.height * scale).rounded(.down))
    }

    // MARK: Gestures

    /// Fit to 3x about the tap point, and back to fit from anywhere when already zoomed.
    @objc private func zoomAtTap(_ gesture: UITapGestureRecognizer) {
        guard zoomScale <= minimumZoomScale + 0.01 else {
            setZoomScale(minimumZoomScale, animated: true)
            return
        }
        let point = gesture.location(in: imageView)
        let size = CGSize(width: bounds.width / Self.doubleTapScale, height: bounds.height / Self.doubleTapScale)
        let rect = CGRect(x: point.x - size.width / 2, y: point.y - size.height / 2, width: size.width, height: size.height)
        zoom(to: rect, animated: true)
    }

    @objc private func handleSingleTap() {
        onSingleTap?()
    }
}
