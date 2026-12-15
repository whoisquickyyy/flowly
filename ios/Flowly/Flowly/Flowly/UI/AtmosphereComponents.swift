import SwiftUI

// MARK: - Reusable Scroll-Aware Atmosphere Tracking

struct AtmosphereScrollOffsetKey: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) {
        value = nextValue()
    }
}

struct AtmosphereScrollModifier: ViewModifier {
    @Binding var scrollOffset: CGFloat
    var coordinateSpaceName: String = "atmosphereScroll"

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content
                .onScrollGeometryChange(for: CGFloat.self) { geo in
                    -(geo.contentOffset.y + geo.contentInsets.top)
                } action: { _, newValue in
                    scrollOffset = newValue
                }
        } else {
            content
                .coordinateSpace(name: coordinateSpaceName)
                .onPreferenceChange(AtmosphereScrollOffsetKey.self) { value in
                    scrollOffset = value
                }
        }
    }
}

extension View {
    /// Tracks vertical scroll offset cleanly for scroll-aware Atmosphere attenuation.
    func atmosphereScrollTracking(_ scrollOffset: Binding<CGFloat>, space: String = "atmosphereScroll") -> some View {
        modifier(AtmosphereScrollModifier(scrollOffset: scrollOffset, coordinateSpaceName: space))
    }

    /// Attaches an invisible GeometryReader anchor on iOS 17 fallback inside the ScrollView header.
    func atmosphereScrollAnchor(space: String = "atmosphereScroll") -> some View {
        background {
            if #unavailable(iOS 18.0) {
                GeometryReader { geo in
                    Color.clear
                        .preference(
                            key: AtmosphereScrollOffsetKey.self,
                            value: geo.frame(in: .named(space)).minY
                        )
                }
            }
        }
    }
}

enum AtmosphereScrollMath {
    static func attenuation(for scrollOffset: CGFloat, fadeDistance: CGFloat = 260) -> Double {
        let scrolled = max(0, -scrollOffset)
        return max(0.0, min(1.0, 1.0 - (scrolled / max(fadeDistance, 1))))
    }
}

// MARK: - Brand Wordmark

struct FlowlyWordmark: View {
    var fontSize: CGFloat = 22
    var dotColor: Color = AtmospherePalette.primaryAccent

    var body: some View {
        HStack(spacing: 1.5) {
            Text("flowly")
                .font(AtmosphereTypography.ui(size: fontSize, weight: .bold))
                .tracking(-0.6)
                .foregroundStyle(AtmospherePalette.primaryText)
            Text(".")
                .font(AtmosphereTypography.ui(size: fontSize, weight: .black))
                .foregroundStyle(dotColor)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Flowly")
    }
}

// MARK: - Editorial Heading

struct EditorialHeading: View {
    let eyebrow: String?
    let title: String
    var titleFont: Font = AtmosphereTypography.greetingName
    var eyebrowColor: Color = AtmospherePalette.secondaryText
    var titleColor: Color = AtmospherePalette.primaryText

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let eyebrow, !eyebrow.isEmpty {
                Text(eyebrow)
                    .font(AtmosphereTypography.eyebrow)
                    .tracking(1.6)
                    .foregroundStyle(eyebrowColor)
            }
            Text(title)
                .font(titleFont)
                .foregroundStyle(titleColor)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
    }
}

// MARK: - Section Header

struct SectionHeader: View {
    let title: String
    var trailingTitle: String? = nil
    var onTrailingTap: (() -> Void)? = nil

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title)
                .font(AtmosphereTypography.sectionTitle)
                .foregroundStyle(AtmospherePalette.primaryText)
                .lineLimit(1)

            Spacer()

            if let trailingTitle, let onTrailingTap {
                Button(action: onTrailingTap) {
                    HStack(spacing: 3) {
                        Text(trailingTitle)
                        Image(systemName: "chevron.right")
                            .font(.system(size: 10, weight: .semibold))
                    }
                    .font(AtmosphereTypography.caption)
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .padding(.vertical, 4)
                    .padding(.leading, 8)
                }
                .buttonStyle(.plain)
            }
        }
    }
}

// MARK: - Glass Control

struct GlassControl<Content: View>: View {
    let action: () -> Void
    var size: CGFloat = 38
    @ViewBuilder let content: () -> Content

    var body: some View {
        Button {
            Haptics.light()
            action()
        } label: {
            content()
                .frame(width: size, height: size)
                .flowlyGlass(in: Circle(), interactive: true)
                .overlay {
                    Circle().stroke(AtmospherePalette.subtleBorder, lineWidth: 0.6)
                }
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Borderless Artwork Card

struct ArtworkCard<Artwork: View>: View {
    let title: String
    let subtitle: String?
    var size: CGFloat = 148
    var cornerRadius: CGFloat = AtmosphereSpacing.radiusMd
    let action: () -> Void
    @ViewBuilder let artwork: () -> Artwork

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 8) {
                artwork()
                    .frame(width: size, height: size)
                    .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                            .stroke(AtmospherePalette.subtleBorder, lineWidth: 0.5)
                    }
                    .shadow(color: .black.opacity(0.42), radius: 14, y: 8)

                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(AtmosphereTypography.cardTitle)
                        .foregroundStyle(AtmospherePalette.primaryText)
                        .lineLimit(1)

                    if let subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(AtmosphereTypography.metadata)
                            .foregroundStyle(AtmospherePalette.secondaryText)
                            .lineLimit(1)
                    }
                }
                .frame(width: size, alignment: .leading)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Compact Borderless Track Row

struct TrackRow: View {
    let track: FfiTrack
    let isCurrent: Bool
    let isPlaying: Bool
    let isLiked: Bool
    let accent: Color
    var onTap: () -> Void
    var onToggleLike: () -> Void
    var onQueueNext: () -> Void
    var onNavigateArtist: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            CachedAsyncImage(
                url: URL(string: track.artworkUrl),
                targetSize: CGSize(width: 48, height: 48)
            ) {
                RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous)
                    .fill(AtmospherePalette.elevatedSurface)
                    .overlay {
                        Image(systemName: "music.note")
                            .font(.caption)
                            .foregroundStyle(AtmospherePalette.mutedText)
                    }
            }
            .frame(width: 48, height: 48)
            .clipShape(RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous))
            .overlay {
                if isCurrent && isPlaying {
                    RoundedRectangle(cornerRadius: AtmosphereSpacing.radiusSm, style: .continuous)
                        .fill(.black.opacity(0.45))
                    Image(systemName: "waveform")
                        .font(.caption.bold())
                        .foregroundStyle(accent)
                }
            }

            VStack(alignment: .leading, spacing: 3) {
                Text(track.title)
                    .font(AtmosphereTypography.bodyMedium)
                    .foregroundStyle(isCurrent ? accent : AtmospherePalette.primaryText)
                    .lineLimit(1)

                Text(track.artist)
                    .font(AtmosphereTypography.metadata)
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .lineLimit(1)
            }

            Spacer(minLength: 8)

            if isCurrent && isPlaying {
                HStack(spacing: 2) {
                    Capsule().fill(accent).frame(width: 2.5, height: 10)
                    Capsule().fill(accent).frame(width: 2.5, height: 15)
                    Capsule().fill(accent).frame(width: 2.5, height: 8)
                }
                .padding(.trailing, 2)
            }

            Button {
                Haptics.light()
                onToggleLike()
            } label: {
                Image(systemName: isLiked ? "heart.fill" : "heart")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(isLiked ? accent : AtmospherePalette.mutedText)
                    .frame(width: 32, height: 32)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isLiked ? "Убрать из любимых" : "Добавить в любимые")

            Menu {
                Button {
                    onQueueNext()
                } label: {
                    Label("Играть следующим", systemImage: "text.insert")
                }
                Button {
                    onToggleLike()
                } label: {
                    Label(isLiked ? "Убрать лайк" : "Мне нравится", systemImage: isLiked ? "heart.slash" : "heart")
                }
                Button {
                    onNavigateArtist()
                } label: {
                    Label("Перейти к артисту", systemImage: "person.wave.2")
                }
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(AtmospherePalette.secondaryText)
                    .frame(width: 28, height: 32)
                    .contentShape(Rectangle())
            }
        }
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        .onTapGesture {
            Haptics.light()
            onTap()
        }
    }
}
