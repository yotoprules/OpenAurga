import SwiftUI

/// The menu over the picture.
struct MenuView: View {
    @ObservedObject var store: Store
    let to: SessionController
    let full: Bool
    let zoomed: Bool
    @State var sound: Bool
    @State var input: Bool
    @State var quality: Int
    @Environment(\.verticalSizeClass) private var height

    /// A phone can be turned while the menu is open, which changes this.
    private var isFull: Bool { UIDevice.current.userInterfaceIdiom == .pad ? full : height == .compact }

    var body: some View {
        NavigationStack {
            Form {
                Section { tiles.listRowInsets(EdgeInsets()).listRowBackground(Color.clear) }
                Section(t("Touch")) {
                    Choice(all: TouchNames.all.map { ($0.0, $0.1, $0.2) } + [(nil, t("Only watch"), t("Sends no input. One finger moves the zoomed picture."))], chosen: input ? store.touch : nil) { new in
                        if let new { store.touch = new }
                        input = new != nil
                        to.setInput(input)
                    }
                    Toggle(isOn: $store.relative) { Named(t("Relative mouse"), t("For games that turn the view with the mouse.")) }
                    SpeedSlider(store: store)
                }
                if input { keys }
                Section(t("Picture")) {
                    Toggle(isOn: $store.cutBars) { Named(t("Cut off black bars"), t("Turn it off while watching a full-screen film.")) }
                    Toggle(isOn: $store.floating) { Named(t("Floating buttons"), t("In full screen. A tap with three fingers always opens this menu.")) }
                    Picker(t("Shape"), selection: $store.shape) {
                        ForEach(Store.shapes.indices, id: \.self) { Text(t(Store.shapes[$0].0)).tag($0) }
                    }
                    if zoomed { Button(t("Back to normal size")) { to.closeMenu { to.resetZoom() } } }
                }
                Section(t("Network bandwidth")) {
                    Choice(all: Store.qualities.indices.map { ($0, t(Store.qualities[$0]), "") }, chosen: quality) {
                        quality = $0
                        to.setQuality($0)
                    }
                }
                Section("AURGA") {
                    if to.device.canWake { Button(t("Wake its computer")) { to.closeMenu { to.wake() } } }
                    Button(t("Restart AURGA")) { to.closeMenu { to.restart() } }
                }
            }
            .navigationTitle(to.device.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button(t("Close")) { to.closeMenu() } } }
        }
        .tint(.accent)
        .environment(\.layoutDirection, Words.mirrored ? .rightToLeft : .leftToRight)
        .onChange(of: store.touch) { _ in to.changed() }
        .onChange(of: store.relative) { _ in to.changed() }
        .onChange(of: store.cutBars) { _ in to.changed() }
        .onChange(of: store.floating) { _ in to.changed() }
        .onChange(of: store.shape) { _ in to.changed() }
    }

    private var tiles: some View {
        HStack(spacing: 8) {
            if input { tile("keyboard", t("Keyboard")) { to.closeMenu { to.toggleKeyboard() } } }
            tile(isFull ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right", isFull ? t("Leave full screen") : t("Full screen")) { to.closeMenu { to.toggleFull() } }
            tile(sound ? "speaker.wave.2" : "speaker.slash", sound ? t("Sound on") : t("Sound off"), on: sound) {
                sound.toggle()
                to.setSound(sound)
            }
            tile("rectangle.portrait.and.arrow.right", t("Disconnect")) { to.closeMenu { to.disconnect() } }
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private func tile(_ image: String, _ name: String, on: Bool = false, _ tap: @escaping () -> Void) -> some View {
        Button(action: tap) {
            VStack(spacing: 6) {
                Image(systemName: image).font(.title3).frame(height: 26)
                Text(name).font(.caption).multilineTextAlignment(.center)
            }
            .foregroundStyle(on ? Color.accent : Color.primary)
            .padding(.vertical, 10).padding(.horizontal, 4)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(on ? Color.accent.opacity(0.16) : Color(uiColor: .secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 12))
        }
        .buttonStyle(.plain)
    }

    private static let ctrlAlt = Hid.ctrl | Hid.alt

    private static var strokes: [(String, Int, Int)] {
        [
            (t("Ctrl+Alt+Del"), ctrlAlt, Hid.delete), (t("Windows key"), Hid.win, 0), ("Alt+Tab", Hid.alt, Hid.tab),
            ("Alt+F4", Hid.alt, Hid.f1 + 3), (t("Ctrl+Shift+Esc"), Hid.ctrl | Hid.shift, Hid.esc), ("Win+D", Hid.win, 7), ("Win+L", Hid.win, 15),
        ] + (1...6).map { ("Ctrl+Alt+F\($0)", ctrlAlt, Hid.f1 + $0 - 1) }
    }

    /// The keys that computers use to open their BIOS, boot menu or recovery.
    private static var start: [(String, Int, Int)] {
        let f = [1, 2, 8, 9, 10, 11, 12].map { ("F\($0)", 0, Hid.f1 + $0 - 1) }
        return [(t("Del"), 0, Hid.delete), (t("Esc"), 0, Hid.esc), (t("Enter"), 0, Hid.enter)] + f
            + [(t("Ctrl+Alt+Esc"), ctrlAlt, Hid.esc), (t("Option (Mac)"), Hid.alt, 0), (t("Cmd+R (Mac)"), Hid.win, 0x15)]
    }

    private func flow(_ all: [(String, Int, Int)], _ tap: @escaping ((String, Int, Int)) -> Void) -> some View {
        Flow(gap: 8) {
            ForEach(all, id: \.0) { k in Button(k.0) { tap(k) }.buttonStyle(.bordered) }
        }
        .padding(.vertical, 4)
    }

    @ViewBuilder private var keys: some View {
        Section(t("Send keys")) {
            flow(MenuView.strokes) { to.stroke($0.1, $0.2) }
            Button(t("Paste text from this device")) { to.closeMenu { to.paste() } }
        }
        Section {
            flow(MenuView.start) { k in to.closeMenu { to.press(k.0, k.1, k.2) } }
        } header: {
            Text(t("Keep pressing"))
        } footer: {
            Text(t("Presses the key over and over until you touch the picture. Restart the computer first, to get into its BIOS or boot menu."))
        }
    }
}

/// Puts views next to each other, and into the next line when they no longer fit.
struct Flow: Layout {
    let gap: CGFloat

    private func places(_ width: CGFloat, _ views: Subviews) -> ([CGRect], CGSize) {
        var all: [CGRect] = []
        var (x, y, line, widest): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
        for v in views {
            let s = v.sizeThatFits(.unspecified)
            if x > 0 && x + s.width > width {
                x = 0
                y += line + gap
                line = 0
            }
            all.append(CGRect(origin: CGPoint(x: x, y: y), size: s))
            x += s.width + gap
            line = max(line, s.height)
            widest = max(widest, x - gap)
        }
        return (all, CGSize(width: widest, height: y + line))
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize { places(proposal.width ?? .infinity, subviews).1 }

    func placeSubviews(in b: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (v, r) in zip(subviews, places(b.width, subviews).0) {
            v.place(at: CGPoint(x: b.minX + r.minX, y: b.minY + r.minY), proposal: ProposedViewSize(r.size))
        }
    }
}
