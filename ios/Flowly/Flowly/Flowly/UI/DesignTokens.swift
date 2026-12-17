import SwiftUI

// MARK: - Atmosphere Modes & Intensity

enum AtmosphereMode: String, CaseIterable, Identifiable {
    case auto = "auto"
    case timeOfDay = "timeOfDay"
    case cover = "cover"
    case manual = "manual"
    case minimal = "minimal"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .auto: return "Авто"
        case .timeOfDay: return "Время суток"
        case .cover: return "Обложка"
        case .manual: return "Вручную"
        case .minimal: return "Минимальный"
        }
    }
}

enum AtmosphereIntensity: String, CaseIterable, Identifiable {
    case low = "low"
    case medium = "medium"
    case high = "high"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .low: return "Спокойная"
        case .medium: return "Сбалансированная"
        case .high: return "Кинематографичная"
        }
    }

    var glowOpacity: Double {
        switch self {
        case .low: return 0.22
        case .medium: return 0.45
        case .high: return 0.72
        }
    }

    var waveOpacity: Double {
        switch self {
        case .low: return 0.0
        case .medium: return 0.24
        case .high: return 0.48
        }
    }

    var artworkOpacity: Double {
        switch self {
        case .low: return 0.0
        case .medium: return 0.26
        case .high: return 0.46
        }
    }
}

enum AtmosphereTimeOfDay: String, CaseIterable, Identifiable {
    case morning
    case day
    case evening
    case night

    var id: String { rawValue }

    static func current(for date: Date = Date()) -> AtmosphereTimeOfDay {
        let hour = Calendar.current.component(.hour, from: date)
        switch hour {
        case 5..<12: return .morning
        case 12..<18: return .day
        case 18..<23: return .evening
        default: return .night
        }
    }

    var greeting: String {
        switch self {
        case .morning: return "ДОБРОЕ УТРО,"
        case .day: return "ДОБРЫЙ ДЕНЬ,"
        case .evening: return "ДОБРЫЙ ВЕЧЕР,"
        case .night: return "ДОБРОЙ НОЧИ,"
        }
    }

    var title: String {
        switch self {
        case .morning: return "Утро"
        case .day: return "День"
        case .evening: return "Вечер"
        case .night: return "Ночь"
        }
    }

    /// Ambient backdrop stops tailored for each time of day.
    var ambientColors: [Color] {
        switch self {
        case .morning:
            // Warm cream & peach on deep void
            return [
                Color(red: 0.94, green: 0.68, blue: 0.52),
                Color(red: 0.78, green: 0.44, blue: 0.36),
                Color(red: 0.22, green: 0.14, blue: 0.14),
                AtmospherePalette.void
            ]
        case .day:
            // Airy slate blue & neutral cool highlights
            return [
                Color(red: 0.34, green: 0.56, blue: 0.78),
                Color(red: 0.22, green: 0.34, blue: 0.48),
                Color(red: 0.12, green: 0.15, blue: 0.22),
                AtmospherePalette.void
            ]
        case .evening:
            // Muted plum, violet & burgundy
            return [
                Color(red: 0.52, green: 0.16, blue: 0.38),
                Color(red: 0.30, green: 0.11, blue: 0.36),
                Color(red: 0.14, green: 0.06, blue: 0.14),
                AtmospherePalette.void
            ]
        case .night:
            // Deep burgundy, crimson glow & OLED void
            return [
                Color(red: 0.62, green: 0.07, blue: 0.18),
                Color(red: 0.32, green: 0.04, blue: 0.10),
                Color(red: 0.12, green: 0.02, blue: 0.05),
                AtmospherePalette.oledBlack
            ]
        }
    }
}

// MARK: - Palette

enum AtmospherePalette {
    static let oledBlack = Color(red: 0.000, green: 0.000, blue: 0.000)       // #000000
    static let void = Color(red: 0.031, green: 0.031, blue: 0.035)            // #080809
    static let surface = Color(red: 0.078, green: 0.078, blue: 0.086)         // #141416
    static let elevatedSurface = Color(red: 0.110, green: 0.110, blue: 0.118) // #1C1C1E

    static let primaryAccent = Color(red: 1.000, green: 0.176, blue: 0.333)   // #FF2D55
    static let primaryText = Color(red: 0.961, green: 0.949, blue: 0.937)     // #F5F2EF
    static let secondaryText = Color(red: 0.745, green: 0.737, blue: 0.761)   // #BEBFC2
    static let mutedText = Color(red: 0.412, green: 0.404, blue: 0.427)       // #69676D

    static let subtleBorder = Color.white.opacity(0.11)
    static let highlightBorder = Color.white.opacity(0.22)
}

// MARK: - Typography (Centralized New York Serif + SF Pro)

enum AtmosphereTypography {
    /// Centralized editorial serif builder (New York via `.design(.serif)`).
    /// Swap implementation here if a custom licensed font is introduced later.
    static func editorialSerif(
        size: CGFloat,
        weight: Font.Weight = .regular,
        italic: Bool = false
    ) -> Font {
        let base = Font.system(size: size, weight: weight, design: .serif)
        return italic ? base.italic() : base
    }

    static func ui(
        size: CGFloat,
        weight: Font.Weight = .regular
    ) -> Font {
        Font.system(size: size, weight: weight, design: .default)
    }

    // Semantic Editorial Styles
    static let heroTitle = editorialSerif(size: 38, weight: .regular, italic: true)
    static let greetingName = editorialSerif(size: 34, weight: .regular, italic: true)
    static let pageTitle = editorialSerif(size: 32, weight: .regular, italic: false)
    static let sectionTitle = editorialSerif(size: 22, weight: .regular, italic: false)
    static let statDisplay = editorialSerif(size: 46, weight: .regular, italic: false)

    // Semantic UI Styles (SF Pro)
    static let eyebrow = ui(size: 11, weight: .semibold)
    static let body = ui(size: 15, weight: .regular)
    static let bodyMedium = ui(size: 15, weight: .medium)
    static let cardTitle = ui(size: 14, weight: .semibold)
    static let metadata = ui(size: 12, weight: .regular)
    static let pill = ui(size: 12, weight: .semibold)
    static let caption = ui(size: 11, weight: .medium)
}

// MARK: - Spacing & Radii

enum AtmosphereSpacing {
    static let pageMargin: CGFloat = 20
    static let sectionGap: CGFloat = 28
    static let itemGap: CGFloat = 12
    static let tightGap: CGFloat = 8
    static let dockClearance: CGFloat = 172

    static let radiusSm: CGFloat = 10
    static let radiusMd: CGFloat = 14
    static let radiusLg: CGFloat = 20
    static let radiusXl: CGFloat = 28
}

// MARK: - Motion

enum AtmosphereMotion {
    static let snappy = Animation.spring(response: 0.30, dampingFraction: 0.84)
    static let organic = Animation.spring(response: 0.52, dampingFraction: 0.88)
    static let backdropTransition = Animation.easeInOut(duration: 0.85)
    static let waveFPS: Double = 12.0
}

// MARK: - Theme Helper

struct AtmosphereTheme {
    let oledEnabled: Bool
    let accent: Color

    var baseBackground: Color {
        oledEnabled ? AtmospherePalette.oledBlack : AtmospherePalette.void
    }

    var surface: Color {
        oledEnabled ? AtmospherePalette.void : AtmospherePalette.surface
    }

    var elevatedSurface: Color {
        AtmospherePalette.elevatedSurface
    }
}

// MARK: - Legacy Compatibility Tokens (Preserved for Phase 3–6 Views)

enum FlowlyTokens {
    static let background = AtmospherePalette.void
    static let surfaceLow = AtmospherePalette.surface
    static let primary = AtmospherePalette.primaryAccent
    static let primarySoft = Color(red: 1.000, green: 0.420, blue: 0.506)
    static let teal = Color(red: 0.369, green: 0.918, blue: 0.831)

    static let pageMargin: CGFloat = AtmosphereSpacing.pageMargin
    static let sectionSpacing: CGFloat = AtmosphereSpacing.sectionGap
    static let dockClearance: CGFloat = AtmosphereSpacing.dockClearance

    static let radiusMd: CGFloat = AtmosphereSpacing.radiusMd
    static let radiusLg: CGFloat = AtmosphereSpacing.radiusLg
    static let radiusXl: CGFloat = AtmosphereSpacing.radiusXl
}
