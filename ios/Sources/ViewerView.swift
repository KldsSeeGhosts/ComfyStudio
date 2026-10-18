import SwiftUI
import UIKit

// MARK: - Viewer (design spec section 4.5)

struct ViewerView: View {
    @Bindable var model: StudioModel
    var resultId: String?

    var body: some View {
        Group {
            if let image = model.latestImage {
                ScrollView([.horizontal, .vertical]) {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                .background(.black)
            } else {
                ContentUnavailableView("No image yet", systemImage: "photo")
                    .background(.black)
            }
        }
        .toolbarBackground(.hidden, for: .navigationBar)
        .toolbarColorScheme(.dark, for: .navigationBar)
        .navigationTitle("Preview")
        .navigationBarTitleDisplayMode(.inline)
    }
}
