import UIKit

/// Key codes as USB numbers them.
enum Hid {
    static let ctrl = 0x01, shift = 0x02, alt = 0x04, win = 0x08
    static let enter = 0x28, esc = 0x29, backspace = 0x2a, tab = 0x2b, f1 = 0x3a, delete = 0x4c
}

/// What gets the keys.
protocol KeyTarget: AnyObject {
    func key(_ key: Int, down: Bool)
    func stroke(_ modifiers: Int, _ key: Int)
    func hideKeyboard()
    func paste()
}

/// Calls a function when a control does something.
extension UIControl {
    func on(_ e: UIControl.Event, _ f: @escaping () -> Void) { addAction(UIAction { _ in f() }, for: e) }
}

/// The keys that the system's keyboard lacks, in a row above it.
final class KeyBar: UIInputView {
    private weak var keys: KeyTarget?
    /// Modifiers that hold for the next key only.
    private var held = 0
    private var holders: [Int: UIButton] = [:]
    private let tick = UIImpactFeedbackGenerator(style: .light)
    private var press: Timer?
    private var down = false

    init(keys: KeyTarget) {
        self.keys = keys
        super.init(frame: CGRect(x: 0, y: 0, width: 320, height: 48), inputViewStyle: .keyboard)
        autoresizingMask = .flexibleWidth
        semanticContentAttribute = .forceLeftToRight

        let row = UIStackView()
        row.spacing = 6
        row.alignment = .center
        for (name, bit) in [(t("Ctrl"), Hid.ctrl), (t("Shift"), Hid.shift), (t("Alt"), Hid.alt)] {
            let b = button(name)
            b.accessibilityLabel = t("{name} for the next key", ["name": name])
            b.on(.touchUpInside) { [weak self] in self?.hold(bit) }
            holders[bit] = b
            row.addArrangedSubview(b)
        }
        let win = button(t("Win"))
        win.on(.touchUpInside) { [weak self] in
            guard let self else { return }
            if self.held & Hid.win != 0 { self.hold(Hid.win) } else { self.tap(Hid.win, 0) }
        }
        win.addGestureRecognizer(UILongPressGestureRecognizer(target: self, action: #selector(holdWin)))
        holders[Hid.win] = win
        row.addArrangedSubview(win)
        var plain = [(t("Esc"), Hid.esc), (t("Tab"), Hid.tab), ("←", 0x50), ("↑", 0x52), ("↓", 0x51), ("→", 0x4f), (t("Del"), Hid.delete),
                     (t("Home"), 0x4a), (t("End"), 0x4d), (t("PgUp"), 0x4b), (t("PgDn"), 0x4e)]
        plain += (0..<12).map { ("F\($0 + 1)", Hid.f1 + $0) }
        plain += [(t("Ins"), 0x49), (t("PrtSc"), 0x46), (t("Pause"), 0x48), (t("ScrLk"), 0x47), (t("Caps"), 0x39), (t("NumLk"), 0x53), (t("Menu"), 0x65)]
        for (name, code) in plain {
            let b = button(name)
            repeating(b, code)
            row.addArrangedSubview(b)
        }

        let scroll = UIScrollView()
        scroll.showsHorizontalScrollIndicator = false
        scroll.contentInset = UIEdgeInsets(top: 0, left: 2, bottom: 0, right: 8)
        scroll.addSubview(row)
        let paste = icon("doc.on.clipboard", t("Paste text")) { [weak self] in self?.keys?.paste() }
        let close = icon("keyboard.chevron.compact.down", t("Hide the keyboard")) { [weak self] in self?.keys?.hideKeyboard() }
        for v in [paste, scroll, close, row] { v.translatesAutoresizingMaskIntoConstraints = false }
        [paste, scroll, close].forEach(addSubview)
        let side = safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            paste.leftAnchor.constraint(equalTo: side.leftAnchor), paste.widthAnchor.constraint(equalToConstant: 44),
            close.rightAnchor.constraint(equalTo: side.rightAnchor), close.widthAnchor.constraint(equalToConstant: 48),
            scroll.leftAnchor.constraint(equalTo: paste.rightAnchor), scroll.rightAnchor.constraint(equalTo: close.leftAnchor),
            row.leftAnchor.constraint(equalTo: scroll.contentLayoutGuide.leftAnchor), row.rightAnchor.constraint(equalTo: scroll.contentLayoutGuide.rightAnchor),
            row.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor), row.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            row.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor),
        ] + [paste, scroll, close].flatMap { [$0.topAnchor.constraint(equalTo: topAnchor), $0.heightAnchor.constraint(equalToConstant: 48)] })
    }

    required init?(coder: NSCoder) { fatalError() }

    private func icon(_ image: String, _ name: String, _ tap: @escaping () -> Void) -> UIButton {
        let b = UIButton(type: .system)
        b.setImage(UIImage(systemName: image), for: .normal)
        b.tintColor = .label
        b.accessibilityLabel = name
        b.on(.touchUpInside, tap)
        return b
    }

    private func button(_ name: String) -> UIButton {
        var c = UIButton.Configuration.filled()
        c.title = name
        c.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 11, bottom: 0, trailing: 11)
        c.background.cornerRadius = 7
        c.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { a in
            var a = a
            a.font = .systemFont(ofSize: 15, weight: .medium)
            return a
        }
        let b = UIButton(configuration: c)
        b.configurationUpdateHandler = { b in
            let on = b.isSelected || b.isHighlighted
            b.configuration?.baseBackgroundColor = on ? .fill : .secondarySystemGroupedBackground
            b.configuration?.baseForegroundColor = on ? .white : .label
        }
        b.heightAnchor.constraint(equalToConstant: 36).isActive = true
        b.widthAnchor.constraint(greaterThanOrEqualToConstant: 42).isActive = true
        b.setContentCompressionResistancePriority(.required, for: .horizontal)
        return b
    }

    /// Holds the key for as long as the finger stays, so the connected computer repeats it.
    private func repeating(_ b: UIButton, _ code: Int) {
        b.on(.touchDown) { [weak self] in
            guard let self, self.held == 0 else { return }
            self.press = Timer.scheduledTimer(withTimeInterval: 0.35, repeats: false) { [weak self] _ in
                self?.down = true
                self?.keys?.key(code, down: true)
            }
        }
        let over = { [weak self] (tapped: Bool) in
            guard let self else { return }
            self.press?.invalidate()
            self.press = nil
            if self.down {
                self.down = false
                self.keys?.key(code, down: false)
            } else if tapped {
                self.tap(0, code)
            }
        }
        b.on(.touchUpInside) { over(true) }
        b.on(.touchUpOutside) { over(false) }
        b.on(.touchCancel) { over(false) }
    }

    private func tap(_ modifiers: Int, _ code: Int) {
        tick.impactOccurred()
        stroke(modifiers, code)
    }

    /// Sends a key together with the modifiers that are held.
    func stroke(_ modifiers: Int, _ code: Int) {
        keys?.stroke(modifiers | held, code)
        if held != 0 { letGo() }
    }

    @objc private func holdWin(_ g: UILongPressGestureRecognizer) { if g.state == .began { hold(Hid.win) } }

    private func hold(_ bit: Int) {
        tick.impactOccurred()
        held ^= bit
        mark()
    }

    func letGo() {
        held = 0
        mark()
    }

    private func mark() { holders.forEach { $1.isSelected = held & $0 != 0 } }
}

/// Has no looks. It takes what the keyboard on the screen types.
final class Typing: UIView, UIKeyInput {
    var typed: (String) -> Void = { _ in }
    var deleted: () -> Void = {}
    var bar: UIView?

    // The keyboard should leave the text alone, and only offer characters that the AURGA can type.
    var autocorrectionType = UITextAutocorrectionType.no
    var autocapitalizationType = UITextAutocapitalizationType.none
    var spellCheckingType = UITextSpellCheckingType.no
    var smartQuotesType = UITextSmartQuotesType.no
    var smartDashesType = UITextSmartDashesType.no
    var smartInsertDeleteType = UITextSmartInsertDeleteType.no
    var keyboardType = UIKeyboardType.asciiCapable

    override var canBecomeFirstResponder: Bool { true }
    override var inputAccessoryView: UIView? { bar }
    /// Otherwise the system keeps taps with three fingers for itself.
    override var editingInteractionConfiguration: UIEditingInteractionConfiguration { .none }

    var hasText: Bool { true }
    func insertText(_ text: String) { typed(text) }
    func deleteBackward() { deleted() }
}

/// The round button over a full-screen picture. It can be dragged out of the way and fades while unused.
final class FloatingButton: UIView {
    /// Where the user put it, in parts of the room there is.
    private var place = CGPoint(x: 1, y: 0.5)
    private var fade: Timer?

    init(menu: @escaping () -> Void, keyboard: @escaping () -> Void) {
        super.init(frame: CGRect(x: 0, y: 0, width: 50, height: 98))
        backgroundColor = UIColor(red: 0.125, green: 0.125, blue: 0.165, alpha: 0.8)
        layer.cornerRadius = 25
        layer.borderWidth = 1
        layer.borderColor = UIColor(white: 1, alpha: 0.35).cgColor
        for (i, (image, name, tap)) in [("line.3.horizontal", t("Menu"), menu), ("keyboard", t("Keyboard"), keyboard)].enumerated() {
            let b = UIButton(type: .system)
            b.setImage(UIImage(systemName: image), for: .normal)
            b.tintColor = .white
            b.accessibilityLabel = name
            b.frame = CGRect(x: 1, y: 1 + i * 48, width: 48, height: 48)
            b.on(.touchUpInside) { [weak self] in
                self?.wake()
                tap()
            }
            addSubview(b)
        }
        addGestureRecognizer(UIPanGestureRecognizer(target: self, action: #selector(drag)))
        wake()
    }

    required init?(coder: NSCoder) { fatalError() }

    func wake() {
        fade?.invalidate()
        layer.removeAllAnimations()
        alpha = 1
        fade = Timer.scheduledTimer(withTimeInterval: 3, repeats: false) { [weak self] _ in
            // Anything below a hundredth would no longer react to touch.
            UIView.animate(withDuration: 0.25, delay: 0, options: .allowUserInteraction) { self?.alpha = 0.3 }
        }
    }

    private var room: CGRect {
        guard let s = superview else { return .zero }
        let r = s.bounds.inset(by: s.safeAreaInsets).insetBy(dx: 6, dy: 6)
        return CGRect(x: r.minX, y: r.minY, width: max(r.width - bounds.width, 1), height: max(r.height - bounds.height, 1))
    }

    @objc private func drag(_ g: UIPanGestureRecognizer) {
        let (r, by) = (room, g.translation(in: superview))
        g.setTranslation(.zero, in: superview)
        place.x = min(max(place.x + by.x / r.width, 0), 1)
        place.y = min(max(place.y + by.y / r.height, 0), 1)
        settle()
        wake()
    }

    /// Puts it back in the same place of a room that may have changed.
    func settle() {
        let r = room
        center = CGPoint(x: r.minX + place.x * r.width + bounds.width / 2, y: r.minY + place.y * r.height + bounds.height / 2)
    }
}
