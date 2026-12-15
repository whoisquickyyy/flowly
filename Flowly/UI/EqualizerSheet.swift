import SwiftUI

struct EqualizerSheet: View {
    @Environment(PlayerStore.self) private var playerStore
    @Environment(AudioEngineManager.self) private var audioEngine
    @Environment(\.dismiss) private var dismiss

    private let builtInPresets: [(name: String, detail: String, icon: String)] = [
        ("Slowed + Reverb", "0.85x темп, зал 42%", "moon.stars.fill"),
        ("Nightcore", "1.20x темп, +2.2 полутона", "bolt.fill"),
        ("Bass boost", "Басы +8 dB на 100 Гц", "speaker.wave.3.fill"),
        ("Concert hall", "Большой зал 40%", "building.columns.fill"),
        ("Vocal clarity", "Подъём вокала", "mic.fill"),
        ("Late night", "Мягкий низ для ночи", "bed.double.fill"),
        ("Warm analog", "Тёплый винтажный тон", "flame.fill")
    ]

    private let eqPresets: [(name: String, bands: [Float])] = [
        ("Flat", [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        ("Bass Boost", [7, 5.5, 3.5, 1.5, 0, 0, 0, 0, 1, 1.5]),
        ("Vocal", [-2, -1, 0, 1, 3, 4, 3, 2, 1, 0]),
        ("Warm", [3, 2, 1, 0, 0, -1, -1, -2, -2, -3]),
        ("V-Shape", [5, 3.5, 1, -1, -2.5, -2, 0, 2, 4, 5])
    ]

    private let freqLabels = ["32", "64", "125", "250", "500", "1K", "2K", "4K", "8K", "16K"]
    private let reverbNames = ["Малая комната", "Средний зал", "Большой зал", "Собор"]

    var body: some View {
        @Bindable var store = playerStore

        NavigationStack {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 14) {
                    // Master Switch Card
                    HStack(spacing: 12) {
                        Image(systemName: "waveform.badge.magnifyingglass")
                            .font(.title3.bold())
                            .foregroundStyle(playerStore.dspMasterEnabled ? playerStore.effectiveAccentColor : .white.opacity(0.6))
                            .frame(width: 38, height: 38)
                            .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 10, style: .continuous))

                        VStack(alignment: .leading, spacing: 2) {
                            Text("Аудио-эффекты (DSP)")
                                .font(.system(size: 14, weight: .bold))
                                .foregroundStyle(.white)
                            Text(playerStore.dspMasterEnabled ? (playerStore.activeDspPresetName ?? "Активно") : "Выключено")
                                .font(.system(size: 11))
                                .foregroundStyle(.white.opacity(0.58))
                        }

                        Spacer()

                        Toggle("", isOn: $store.dspMasterEnabled)
                            .labelsHidden()
                            .tint(playerStore.effectiveAccentColor)
                    }
                    .padding(14)
                    .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .stroke(.white.opacity(0.14), lineWidth: 0.7)
                    }

                    // Vitrine Built-In Presets Strip
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Пресеты")
                            .font(.system(size: 13, weight: .bold))
                            .foregroundStyle(.white.opacity(0.75))

                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 8) {
                                ForEach(builtInPresets, id: \.name) { preset in
                                    let active = playerStore.dspMasterEnabled && playerStore.activeDspPresetName == preset.name
                                    Button {
                                        Haptics.light()
                                        withAnimation(.spring(response: 0.3, dampingFraction: 0.85)) {
                                            playerStore.applyVitrinePreset(preset.name)
                                        }
                                    } label: {
                                        VStack(alignment: .leading, spacing: 4) {
                                            HStack(spacing: 5) {
                                                Image(systemName: preset.icon)
                                                    .font(.caption.bold())
                                                Text(preset.name)
                                                    .font(.system(size: 13, weight: .bold))
                                            }
                                            Text(preset.detail)
                                                .font(.system(size: 11))
                                                .opacity(0.7)
                                        }
                                        .padding(.horizontal, 12)
                                        .padding(.vertical, 10)
                                        .background(active ? playerStore.effectiveAccentColor : .white.opacity(0.08), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                                        .foregroundStyle(.white)
                                        .overlay {
                                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                                .stroke(active ? .white.opacity(0.35) : .white.opacity(0.1), lineWidth: 0.6)
                                        }
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                    }

                    // Card 1: Bass Boost
                    VitrineEffectCard(
                        title: "Bass Boost",
                        subtitle: playerStore.bassBoostEnabled ? "Усиление +\(Int(playerStore.bassBoostDb)) dB" : "Подъём низких частот",
                        isOn: $store.bassBoostEnabled,
                        accent: playerStore.effectiveAccentColor,
                        onToggle: { if $0 { playerStore.dspMasterEnabled = true } }
                    ) {
                        dspSliderRow(
                            title: "Усиление",
                            valueText: "+\(Int(playerStore.bassBoostDb)) dB",
                            value: $store.bassBoostDb,
                            range: 0...14,
                            step: 0.5
                        )
                    }

                    // Card 2: Reverb
                    VitrineEffectCard(
                        title: "Reverb (Эхо и сцена)",
                        subtitle: playerStore.reverbEnabled ? "\(reverbNames[min(max(playerStore.reverbPresetIndex, 0), 3)]) • \(Int(playerStore.reverbMix))%" : "Акустика зала",
                        isOn: $store.reverbEnabled,
                        accent: playerStore.effectiveAccentColor,
                        onToggle: { if $0 { playerStore.dspMasterEnabled = true } }
                    ) {
                        VStack(spacing: 12) {
                            dspSliderRow(
                                title: "Микс",
                                valueText: "\(Int(playerStore.reverbMix))%",
                                value: $store.reverbMix,
                                range: 0...70,
                                step: 1
                            )

                            Picker("Комната", selection: $store.reverbPresetIndex) {
                                ForEach(0..<reverbNames.count, id: \.self) { idx in
                                    Text(reverbNames[idx]).tag(idx)
                                }
                            }
                            .pickerStyle(.segmented)
                        }
                    }

                    // Card 3: Speed & Pitch (Slowed / Nightcore)
                    VitrineEffectCard(
                        title: "Скорость и тональность",
                        subtitle: playerStore.speedEnabled ? String(format: "%.2fx • %+.1f пт", playerStore.speedRate, playerStore.pitchCents / 100.0) : "Slowed / Nightcore",
                        isOn: $store.speedEnabled,
                        accent: playerStore.effectiveAccentColor,
                        onToggle: { if $0 { playerStore.dspMasterEnabled = true } }
                    ) {
                        VStack(spacing: 12) {
                            dspSliderRow(
                                title: "Скорость",
                                valueText: String(format: "%.2fx", playerStore.speedRate),
                                value: $store.speedRate,
                                range: 0.72...1.32,
                                step: 0.01
                            )

                            dspSliderRow(
                                title: "Тон (полутона)",
                                valueText: String(format: "%+.1f", playerStore.pitchCents / 100.0),
                                value: $store.pitchCents,
                                range: -600...600,
                                step: 25
                            )
                        }
                    }

                    // Card 4: 10-Band Equalizer
                    VitrineEffectCard(
                        title: "10-полосный эквалайзер",
                        subtitle: playerStore.eqEnabled ? playerStore.activeEqPresetName : "Кривая АЧХ",
                        isOn: $store.eqEnabled,
                        accent: playerStore.effectiveAccentColor
                    ) {
                        VStack(spacing: 12) {
                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(spacing: 8) {
                                    ForEach(eqPresets, id: \.name) { preset in
                                        let selected = playerStore.activeEqPresetName == preset.name
                                        Button(preset.name) {
                                            Haptics.light()
                                            playerStore.applyEqPreset(name: preset.name, bands: preset.bands)
                                        }
                                        .font(.caption.weight(.semibold))
                                        .padding(.horizontal, 12)
                                        .padding(.vertical, 6)
                                        .background(selected ? playerStore.effectiveAccentColor : .white.opacity(0.1), in: Capsule())
                                        .foregroundStyle(.white)
                                    }
                                }
                            }

                            HStack(spacing: 6) {
                                ForEach(0..<10, id: \.self) { idx in
                                    VStack(spacing: 6) {
                                        Text("\(Int(playerStore.eqBands[idx].rounded()))")
                                            .font(.system(size: 10).monospacedDigit())
                                            .foregroundStyle(.white.opacity(0.6))

                                        Slider(
                                            value: Binding(
                                                get: { Double(playerStore.eqBands[idx]) },
                                                set: { playerStore.updateEqBand(index: idx, db: Float($0)) }
                                            ),
                                            in: -12...12,
                                            step: 0.5
                                        )
                                        .rotationEffect(.degrees(-90))
                                        .frame(width: 100, height: 24)
                                        .frame(width: 24, height: 100)
                                        .tint(playerStore.effectiveAccentColor)

                                        Text(freqLabels[idx])
                                            .font(.system(size: 9, weight: .semibold))
                                            .foregroundStyle(.white.opacity(0.55))
                                    }
                                    .frame(maxWidth: .infinity)
                                }
                            }
                        }
                    }

                    // Card 5: Output & Balance (Always open, Vitrine style)
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Выход и баланс")
                            .font(.system(size: 13, weight: .bold))
                            .foregroundStyle(.white)

                        dspSliderRow(
                            title: "Предусиление",
                            valueText: String(format: "%+.1f dB", playerStore.preampDb),
                            value: $store.preampDb,
                            range: -6...6,
                            step: 0.5
                        )

                        let panPct = Int((playerStore.stereoPan * 100).rounded())
                        dspSliderRow(
                            title: "Баланс",
                            valueText: panPct == 0 ? "Центр" : (panPct < 0 ? "L \(abs(panPct))" : "R \(panPct)"),
                            value: $store.stereoPan,
                            range: -1...1,
                            step: 0.05
                        )

                        Text("Вывод: \(audioEngine.currentOutputDeviceName)")
                            .font(.system(size: 11))
                            .foregroundStyle(.white.opacity(0.5))
                    }
                    .padding(14)
                    .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .stroke(.white.opacity(0.12), lineWidth: 0.6)
                    }
                }
                .padding(.horizontal, FlowlyTokens.pageMargin)
                .padding(.vertical, 12)
            }
            .background {
                AtmosphereBackground(
                    mode: playerStore.atmosphereMode,
                    intensity: .low,
                    coverPalette: playerStore.coverPalette,
                    accent: playerStore.brandAccentColor,
                    oledEnabled: true,
                    grainEnabled: playerStore.atmosphereGrainEnabled,
                    showWaves: false
                )
            }
            .navigationTitle("Аудио-эффекты")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Сброс") {
                        Haptics.light()
                        withAnimation { playerStore.resetVitrineDSP() }
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Готово") { dismiss() }
                }
            }
        }
    }

    private func dspSliderRow(
        title: String,
        valueText: String,
        value: Binding<Float>,
        range: ClosedRange<Double>,
        step: Double
    ) -> some View {
        VStack(spacing: 4) {
            HStack {
                Text(title)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(.white.opacity(0.85))
                Spacer()
                Text(valueText)
                    .font(.system(size: 12, weight: .semibold).monospacedDigit())
                    .foregroundStyle(.white.opacity(0.7))
            }
            Slider(
                value: Binding(
                    get: { Double(value.wrappedValue) },
                    set: { value.wrappedValue = Float($0) }
                ),
                in: range,
                step: step
            )
            .tint(playerStore.effectiveAccentColor)
        }
    }
}

private struct VitrineEffectCard<Content: View>: View {
    let title: String
    let subtitle: String
    @Binding var isOn: Bool
    let accent: Color
    var onToggle: ((Bool) -> Void)? = nil
    @ViewBuilder var content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.system(size: 13, weight: .bold))
                        .foregroundStyle(.white)
                    Text(subtitle)
                        .font(.system(size: 11))
                        .foregroundStyle(.white.opacity(0.58))
                }
                Spacer()
                Toggle("", isOn: $isOn)
                    .labelsHidden()
                    .tint(accent)
                    .onChange(of: isOn) { _, newVal in
                        onToggle?(newVal)
                    }
            }

            if isOn {
                Divider().overlay(.white.opacity(0.1))
                content()
                    .transition(.opacity.combined(with: .move(edge: .top)))
            }
        }
        .padding(14)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(isOn ? accent.opacity(0.45) : .white.opacity(0.12), lineWidth: isOn ? 0.9 : 0.6)
        }
        .animation(.spring(response: 0.32, dampingFraction: 0.85), value: isOn)
    }
}
