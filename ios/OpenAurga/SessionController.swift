import AVFoundation
import SwiftUI
import UIKit

/// Passes touches on as they are, without deciding what they mean.
final class TouchArea: UIView {
    enum Phase { case began, moved, ended, cancelled }

    /// Gets every finger that is on this view, and the ones that just left it.
    var touched: (TouchArea, [UITouch], Set<UITouch>, Phase, UIEvent?) -> Void = { _, _, _, _, _ in }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isMultipleTouchEnabled = true
    }

    required init?(coder: NSCoder) { fatalError() }

    private func tell(_ touches: Set<UITouch>, _ phase: Phase, _ e: UIEvent?) {
        let here = (e?.touches(for: self) ?? touches).filter { $0.phase != .ended && $0.phase != .cancelled }
        touched(self, here.sorted { $0.timestamp < $1.timestamp }, touches, phase, e)
    }

    override func touchesBegan(_ t: Set<UITouch>, with e: UIEvent?) { tell(t, .began, e) }
    override func touchesMoved(_ t: Set<UITouch>, with e: UIEvent?) { tell(t, .moved, e) }
    override func touchesEnded(_ t: Set<UITouch>, with e: UIEvent?) { tell(t, .ended, e) }
    override func touchesCancelled(_ t: Set<UITouch>, with e: UIEvent?) { tell(t, .cancelled, e) }
}

final class VideoView: UIView {
    override class var layerClass: AnyClass { AVSampleBufferDisplayLayer.self }
    var video: AVSampleBufferDisplayLayer { layer as! AVSampleBufferDisplayLayer }
}

final class Padded: UILabel {
    private let space = UIEdgeInsets(top: 9, left: 16, bottom: 9, right: 16)
    override func drawText(in r: CGRect) { super.drawText(in: r.inset(by: space)) }
    override func sizeThatFits(_ size: CGSize) -> CGSize {
        let s = super.sizeThatFits(CGSize(width: size.width - 32, height: size.height))
        return CGSize(width: ceil(s.width) + 32, height: ceil(s.height) + 18)
    }
}

/// The picture of the connected computer, with everything that controls it.
final class SessionController: UIViewController, GestureTarget, KeyTarget, UISheetPresentationControllerDelegate {
    let device: Device
    private let model: AppModel
    private var store: Store { model.store }
    private let session: Session
    private let sound: SoundPlayer
    private var player: VideoPlayer?

    private let picture = TouchArea()
    private let video = VideoView()
    private let note = Padded()
    private let bar = UIView()
    private let name = UILabel()
    private let status = UILabel()
    private let pad = TouchArea()
    private let hint = UILabel()
    private let buttons = UIStackView()
    private let typing = Typing()
    private lazy var keyBar = KeyBar(keys: self)
    private lazy var floating = FloatingButton(menu: { [weak self] in self?.openMenu() }, keyboard: { [weak self] in self?.toggleKeyboard() })

    private var inputOn: Bool
    private var soundOn: Bool
    private var quality: Int

    private var port = Viewport()
    private lazy var gestures = Gestures(to: self) { after, what in
        let w = DispatchWorkItem(block: what)
        DispatchQueue.main.asyncAfter(deadline: .now() + after, execute: w)
        return { w.cancel() }
    }

    /// Size of the pictures, and the part of them that holds the desktop.
    private var size = (w: 0, h: 0)
    private var desktop = Area()

    /// The pointer's place on the desktop, in 0..1.
    private var x = 0.5
    private var y = 0.5
    private var held = 0
    private var restX = 0.0
    private var restY = 0.0

    private var isConnected = true
    private var hasSignal = true
    private var full = false
    private var keyboardOpen = false
    /// From the bottom of the view.
    private var keyboardHeight = 0.0
    private var explained = false
    private var over = false
    private var menuOpen = false

    init(model: AppModel, device: Device, session: Session, sound: SoundPlayer) {
        (self.model, self.device, self.session, self.sound) = (model, device, session, sound)
        inputOn = model.store.input
        soundOn = model.store.sound
        quality = device.quality
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemGroupedBackground
        // The picture, the keys and the pointer are the same in every language. Only the words turn around.
        let direction: UISemanticContentAttribute = Words.mirrored ? .forceRightToLeft : .forceLeftToRight
        view.semanticContentAttribute = .forceLeftToRight

        picture.backgroundColor = .black
        picture.clipsToBounds = true
        picture.isAccessibilityElement = true
        picture.accessibilityLabel = t("Picture of the connected computer")
        picture.accessibilityTraits = .allowsDirectInteraction
        video.isUserInteractionEnabled = false
        video.video.videoGravity = .resize
        picture.addSubview(video)

        note.font = .preferredFont(forTextStyle: .subheadline)
        note.textColor = .white
        note.textAlignment = .center
        note.numberOfLines = 0
        note.backgroundColor = UIColor(white: 0, alpha: 0.85)
        note.layer.cornerRadius = 10
        note.clipsToBounds = true
        note.isHidden = true

        name.text = device.title
        name.font = .preferredFont(forTextStyle: .headline)
        status.font = .monospacedDigitSystemFont(ofSize: 12, weight: .regular)
        status.textColor = .secondaryLabel
        for l in [name, status] { l.adjustsFontSizeToFitWidth = true; l.minimumScaleFactor = 0.7 }
        let words = UIStackView(arrangedSubviews: [name, status])
        words.axis = .vertical
        let line = UIStackView(arrangedSubviews: [
            words,
            icon("keyboard", t("Keyboard")) { [weak self] in self?.toggleKeyboard() },
            icon("arrow.up.left.and.arrow.down.right", t("Full screen")) { [weak self] in self?.toggleFull() },
            icon("line.3.horizontal", t("Menu")) { [weak self] in self?.openMenu() },
        ])
        line.alignment = .center
        for v in [bar, line, words] as [UIView] { v.semanticContentAttribute = direction }
        for l in [name, status] { l.textAlignment = Words.mirrored ? .right : .left }
        line.translatesAutoresizingMaskIntoConstraints = false
        bar.addSubview(line)
        NSLayoutConstraint.activate([
            line.leftAnchor.constraint(equalTo: bar.leftAnchor, constant: 10), line.rightAnchor.constraint(equalTo: bar.rightAnchor, constant: -10),
            line.topAnchor.constraint(equalTo: bar.topAnchor), line.bottomAnchor.constraint(equalTo: bar.bottomAnchor),
        ])

        pad.backgroundColor = .secondarySystemGroupedBackground
        pad.layer.cornerRadius = 16
        pad.isAccessibilityElement = true
        pad.accessibilityLabel = t("Trackpad")
        pad.accessibilityTraits = .allowsDirectInteraction
        hint.font = .preferredFont(forTextStyle: .footnote)
        hint.textColor = .secondaryLabel
        hint.textAlignment = .center
        hint.numberOfLines = 0
        hint.adjustsFontSizeToFitWidth = true
        hint.minimumScaleFactor = 0.6
        pad.addSubview(hint)

        buttons.distribution = .fillEqually
        buttons.spacing = 8
        for (title, bit) in [(t("Left button"), Gestures.left), (t("Right button"), Gestures.right)] {
            var c = UIButton.Configuration.filled()
            c.title = title
            c.baseBackgroundColor = .secondarySystemGroupedBackground
            c.baseForegroundColor = .label
            c.background.cornerRadius = 12
            let b = UIButton(configuration: c)
            b.on(.touchDown) { [weak self] in self?.press(bit, true) }
            for e in [UIControl.Event.touchUpInside, .touchUpOutside, .touchCancel] { b.on(e) { [weak self] in self?.press(bit, false) } }
            buttons.addArrangedSubview(b)
        }

        for a in [picture, pad] { a.touched = { [weak self] in self?.touched($0, $1, $2, $3, $4) } }
        picture.addGestureRecognizer(UIHoverGestureRecognizer(target: self, action: #selector(hovered)))
        let wheel = UIPanGestureRecognizer(target: self, action: #selector(scrolled))
        wheel.allowedScrollTypesMask = .all
        wheel.allowedTouchTypes = []
        picture.addGestureRecognizer(wheel)

        typing.bar = keyBar
        typing.typed = { [weak self] in self?.typed($0) }
        typing.deleted = { [weak self] in self?.typedKey(0, Hid.backspace) }
        typing.isAccessibilityElement = false
        [typing, picture, bar, pad, buttons, note, floating].forEach(view.addSubview)

        for n in [UIResponder.keyboardWillChangeFrameNotification, UIResponder.keyboardWillHideNotification] {
            NotificationCenter.default.addObserver(self, selector: #selector(keyboardMoves), name: n, object: nil)
        }
        NotificationCenter.default.addObserver(self, selector: #selector(left), name: UIApplication.willResignActiveNotification, object: nil)
        logTouch()
        describeTouch()
        player = VideoPlayer(session: session, layer: video.video, cutBars: store.cutBars, onSize: { [weak self] w, h in
            self?.size = (w, h)
            self?.desktop = Area(x: 0, y: 0, w: w, h: h)
            self?.view.setNeedsLayout()
        }, onDesktop: { [weak self] in
            self?.desktop = $0
            self?.view.setNeedsLayout()
        })
    }

    private func icon(_ image: String, _ name: String, _ tap: @escaping () -> Void) -> UIButton {
        let b = UIButton(type: .system)
        b.setImage(UIImage(systemName: image), for: .normal)
        b.accessibilityLabel = name
        b.on(.touchUpInside, tap)
        b.widthAnchor.constraint(equalToConstant: 46).isActive = true
        b.heightAnchor.constraint(equalToConstant: 46).isActive = true
        b.setContentCompressionResistancePriority(.required, for: .horizontal)
        return b
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        // Gets the keys of a connected keyboard.
        becomeFirstResponder()
    }

    /// Call it before taking the screen away.
    func end() {
        over = true
        letGo()
        typing.resignFirstResponder()
        player?.stop()
        player = nil
    }

    // Layout, turning the device and full screen

    private var wide: Bool { view.bounds.width > view.bounds.height }
    private var tablet: Bool { traitCollection.userInterfaceIdiom == .pad }

    override var prefersStatusBarHidden: Bool { full }
    override var prefersHomeIndicatorAutoHidden: Bool { full }
    /// The first swipe from an edge goes to the computer, and a second one to the system.
    override var preferredScreenEdgesDeferringSystemGestures: UIRectEdge { full ? .all : [] }

    private var shape: Bool?

    /// Turned on its side, the device shows the picture alone. Upright, there is a trackpad below it.
    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        guard shape != wide else { return }
        shape = wide
        setFull(wide)
    }

    func toggleFull() {
        if tablet { return setFull(!full) }
        // Turning the picture is what makes it full on a phone.
        model.root?.turn(to: full ? .portrait : .landscape)
    }

    private func setFull(_ on: Bool) {
        if full != on { port.reset() }
        full = on
        view.backgroundColor = on ? .black : .systemGroupedBackground
        model.root?.update()
        view.setNeedsLayout()
    }

    /// Gives every part its place, for the current shape of the window and keyboard.
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let all = view.bounds
        let safe = all.inset(by: view.safeAreaInsets)
        let upright = !full && !wide
        let bottom = min(safe.maxY, all.maxY - keyboardHeight)
        bar.isHidden = full
        pad.isHidden = !(upright && inputOn)
        buttons.isHidden = pad.isHidden || keyboardOpen || store.touch.isScreen
        floating.isHidden = !(full && store.floating && !keyboardOpen)
        if full {
            // The keyboard goes over the picture, which then follows the pointer.
            picture.frame = all
        } else {
            bar.frame = CGRect(x: safe.minX, y: safe.minY, width: safe.width, height: 50)
            let top = bar.frame.maxY
            if pad.isHidden {
                picture.frame = CGRect(x: safe.minX, y: top, width: safe.width, height: max(bottom - top, 1))
            } else {
                // As wide as the screen, but never so tall that no trackpad is left.
                let h = min(all.width / aspect, (bottom - top) * 0.6)
                picture.frame = CGRect(x: all.minX, y: top, width: all.width, height: h)
                let foot = bottom - 12 - (buttons.isHidden ? 0 : 64)
                let head: CGFloat = picture.frame.maxY + 12
                let left: CGFloat = max(foot - head, 1)
                pad.frame = CGRect(x: safe.minX + 12, y: head, width: safe.width - 24, height: left)
                buttons.frame = CGRect(x: pad.frame.minX, y: pad.frame.maxY + 8, width: pad.frame.width, height: 56)
                hint.frame = pad.bounds.insetBy(dx: 16, dy: 8)
            }
        }
        layoutPicture()
        layoutNote()
        floating.settle()
    }

    private func layoutNote() {
        let room = picture.frame.intersection(view.bounds.inset(by: view.safeAreaInsets)).insetBy(dx: 12, dy: 12)
        guard !room.isNull else { return }
        let s = note.sizeThatFits(CGSize(width: room.width, height: 1000))
        let w = min(s.width, room.width)
        note.frame = CGRect(x: room.midX - w / 2, y: room.minY, width: w, height: s.height)
    }

    private var aspect: Double {
        let chosen = Store.shapes[store.shape].1
        return chosen > 0 ? chosen : desktop.w > 0 && desktop.h > 0 ? Double(desktop.w) / Double(desktop.h) : 16 / 9
    }

    private func layoutPicture() {
        let b = picture.bounds
        let covered = full ? keyboardHeight : 0
        port.shape(aspect)
        port.area(width: b.width, height: b.height, visible: b.height - covered)
        if keyboardOpen && !placed { port.follow(x, y) }
        moveVideo()
    }

    /// Stretches the video so that the desktop, without black bars, fills its place.
    private func moveVideo() {
        guard size.w > 0, desktop.w > 0, desktop.h > 0 else { return }
        let (sx, sy) = (port.w / Double(desktop.w), port.h / Double(desktop.h))
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        video.frame = CGRect(x: port.x - Double(desktop.x) * sx, y: port.y - Double(desktop.y) * sy, width: Double(size.w) * sx, height: Double(size.h) * sy)
        CATransaction.commit()
    }

    // News from the session

    func connected(_ on: Bool) {
        isConnected = on
        if !on { letGo() }
        showNote()
    }

    func signal(_ on: Bool) {
        hasSignal = on
        showNote()
    }

    private var passing: String?
    private var pass: Timer?

    /// Shows a message over the picture for a few seconds.
    func say(_ text: String) {
        passing = text
        UIAccessibility.post(notification: .announcement, argument: text)
        pass?.invalidate()
        pass = Timer.scheduledTimer(withTimeInterval: 4, repeats: false) { [weak self] _ in
            self?.passing = nil
            self?.showNote()
        }
        showNote()
    }

    private func showNote() {
        let text = !isConnected ? t("Connection lost. Reconnecting...")
            : pressing.map { t("Pressing {key} over and over. Touch the picture to stop.", ["key": $0.name]) }
            ?? (!hasSignal ? t("No picture from the connected computer") : passing)
        note.text = text
        note.isHidden = text == nil
        layoutNote()
    }

    private var before = (shown: 0, decoding: 0.0)
    private var second = 0

    /// Comes once a second.
    func stats(_ f: [Int]) {
        guard let now = player?.count, f.count >= 7 else { return }
        let fps = max(now.shown - before.shown, 0)
        let decode = fps > 0 ? (now.decoding - before.decoding) / Double(fps) * 1000 : 0
        before = now
        status.text = t("{width} x {height}   {fps} fps   network {delay} ms", ["width": size.w, "height": size.h, "fps": fps, "delay": f[2] / 1000])
        if second % 10 == 0 {
            Log.line("received \(f[0]), showed \(now.shown), \(fps) fps, " + String(format: "decoding %.1f ms, network %.1f ms, input %.1f ms", decode, Double(f[2]) / 1000, Double(f[3]) / 1000)
                + ", lost \(f[1]), repeated \(f[4]), rebuilt \(f[5]), reconnects \(f[6])")
        }
        second += 1
    }

    // Touch

    /// The view that the current touch began on. Fingers on the other one do nothing meanwhile.
    private weak var active: TouchArea?
    private var touchOnPicture = true
    private var numbers: [ObjectIdentifier: Int] = [:]
    private var lastReport = 0.0
    private var asScreen: Bool { touchOnPicture && store.touch.isScreen }

    /// While the keyboard is open, fingers move the picture in the modes in which they otherwise touch the
    /// computer, because the keyboard leaves little room for it. A tap still gets through.
    private var moving = false
    /// The user has moved the picture since the keyboard opened, so it no longer goes to the pointer by itself.
    private var placed = false
    private var zoomedBefore = false
    private var tapAt = CGPoint.zero
    private var stopping = false

    var controls: Bool { inputOn && !moving }

    private func touched(_ area: TouchArea, _ here: [UITouch], _ changed: Set<UITouch>, _ phase: TouchArea.Phase, _ event: UIEvent?) {
        guard !over, active == nil || active === area else { return }
        let onPicture = area === picture
        if active == nil {
            guard phase == .began else { return }
            active = area
            numbers = [:]
            stopping = pressing != nil
            stopPressing()
            touchOnPicture = onPicture
            moving = onPicture && keyboardOpen && inputOn && !store.relative && store.touch != .trackpad
        }
        defer { if here.isEmpty { active = nil } }
        // The touch that ends the pressing does nothing else.
        if stopping { return }
        let time = event?.timestamp ?? ProcessInfo.processInfo.systemUptime
        if onPicture, let first = changed.first {
            if first.type == .indirectPointer { return realMouse(first.location(in: picture), here.isEmpty ? [] : event?.buttonMask ?? .primary, event?.modifierFlags ?? []) }
            if first.type == .pencil && !store.touch.isScreen { return pen(first, phase) }
            if inputOn && !moving && store.touch.isScreen { sendTouch(here, changed, phase, time) }
        }
        if phase == .cancelled { return gestures.cancel() }
        gestures.touch(here.map { let p = $0.location(in: area); return Gestures.Finger(id: number($0), x: p.x, y: p.y) }, time: time)
    }

    /// The lowest number that no other finger has.
    private func number(_ touch: UITouch) -> Int {
        let id = ObjectIdentifier(touch)
        if let n = numbers[id] { return n }
        let n = (0...).first { !numbers.values.contains($0) }!
        numbers[id] = n
        return n
    }

    /// Passes fingers on as those of a touchscreen that is plugged into the computer.
    private func sendTouch(_ here: [UITouch], _ changed: Set<UITouch>, _ phase: TouchArea.Phase, _ time: Double) {
        if phase == .moved && time - lastReport < 0.012 { return }
        lastReport = time
        let gone = phase == .ended || phase == .cancelled ? changed.filter { !here.contains($0) } : []
        let all = (here.map { ($0, true) } + gone.map { ($0, false) }).sorted { number($0.0) < number($1.0) }
        report(all.map { touch, down in
            let p = touch.location(in: picture)
            return (number(touch), port.toDesktop(p.x, p.y), down)
        }, time)
        // Where the picture goes when the keyboard opens.
        if let p = all.first?.0.location(in: picture) { place(p.x, p.y) }
        gone.forEach { numbers[ObjectIdentifier($0)] = nil }
    }

    /// Fingers by their number and place on the desktop, and whether they are down.
    private func report(_ all: [(Int, (x: Double, y: Double), Bool)], _ time: Double) {
        let windows = store.touch == .windows
        let fingers = all.map { id, at, down -> TouchReports.Finger in
            let (x, y) = (min(max(at.x, 0), 1), min(max(at.y, 0), 1))
            guard windows else { return .init(id: id, x: x, y: y, down: down) }
            return .init(id: id, x: TouchReports.withBars(x, start: desktop.x, length: desktop.w, whole: size.w),
                         y: TouchReports.withBars(y, start: desktop.y, length: desktop.h, whole: size.h), down: down)
        }
        guard let first = fingers.first else { return }
        (windows ? TouchReports.windows(fingers, time: time) : [TouchReports.single(first)]).forEach(session.report)
    }

    func tapped() {
        guard moving, inputOn else { return }
        place(tapAt.x, tapAt.y)
        if store.touch == .direct {
            send()
            press(Gestures.left, true)
            return press(Gestures.left, false)
        }
        let at = port.toDesktop(tapAt.x, tapAt.y)
        report([(0, at, true)], ProcessInfo.processInfo.systemUptime)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in self?.report([(0, at, false)], ProcessInfo.processInfo.systemUptime) }
    }

    func touched(x: Double, y: Double) {
        tapAt = CGPoint(x: x, y: y)
        if inputOn && !moving && touchOnPicture && store.touch == .direct && !store.relative { place(x, y) }
    }

    func moved(x: Double, y: Double, dx: Double, dy: Double, seconds: Double) {
        if asScreen { return }
        if touchOnPicture && store.touch == .direct && !store.relative {
            place(x, y)
            return send()
        }
        // Slow movements are for aiming, and fast ones for getting across the screen.
        let speed = store.speed / 100 * (1 + min(max((hypot(dx, dy) / seconds - 250) / 900, 0), 1.6))
        if store.relative {
            let scale = port.w > 1 ? Double(desktop.w) / port.w : 1
            restX += dx * speed * scale
            restY += dy * speed * scale
            let (mx, my) = (Int(restX), Int(restY))
            restX -= Double(mx)
            restY -= Double(my)
            if mx != 0 || my != 0 { session.mouseMove(buttons: held, dx: mx, dy: my, wheel: 0) }
            return
        }
        // The desktop is small on an upright phone, so the pointer follows the size it has in full screen.
        let w = touchOnPicture ? port.w : port.w * 1.3
        self.x = min(max(self.x + dx * speed / w, 0), 1)
        self.y = min(max(self.y + dy * speed / w * aspect, 0), 1)
        port.follow(self.x, self.y)
        moveVideo()
        send()
    }

    /// Puts the pointer where this point of the picture is.
    private func place(_ atX: Double, _ atY: Double) {
        let p = port.toDesktop(atX, atY)
        x = min(max(p.x, 0), 1)
        y = min(max(p.y, 0), 1)
    }

    private func send(wheel: Int = 0) {
        guard inputOn else { return }
        if store.relative {
            session.mouseMove(buttons: held, dx: 0, dy: 0, wheel: wheel)
        } else {
            session.mouse(buttons: held, x: x, y: y, wheel: wheel)
        }
    }

    private func press(_ bit: Int, _ down: Bool) {
        held = down ? held | bit : held & ~bit
        send()
    }

    func click(_ button: Int) {
        if asScreen { return }
        press(button, true)
        press(button, false)
    }

    func hold(_ down: Bool) {
        if asScreen { return }
        if down { UIImpactFeedbackGenerator(style: .medium).impactOccurred() }
        press(Gestures.left, down)
    }

    func scroll(_ steps: Int) { if !asScreen { send(wheel: steps) } }

    func zoom(_ factor: Double, x: Double, y: Double) {
        if asScreen && inputOn && !moving { return }
        placed = true
        // On the trackpad there is no point below the fingers, so it zooms towards the pointer.
        if touchOnPicture { port.zoom(by: factor, atX: x, atY: y) } else { port.zoom(by: factor, atX: port.x + self.x * port.w, atY: port.y + self.y * port.h) }
        moveVideo()
    }

    func pan(dx: Double, dy: Double) {
        if asScreen && inputOn && !moving { return }
        placed = true
        port.pan(dx: dx, dy: dy)
        moveVideo()
    }

    func keyboard() { toggleKeyboard() }
    func menu() { openMenu() }

    // Pen and mouse

    /// A pen points directly. Touching with it holds the left button.
    private func pen(_ touch: UITouch, _ phase: TouchArea.Phase) {
        let p = touch.location(in: picture)
        place(p.x, p.y)
        switch phase {
        case .began:
            send()
            press(Gestures.left, true)
        case .moved: send()
        case .ended, .cancelled: press(Gestures.left, false)
        }
    }

    /// A mouse that is connected to the phone or tablet.
    private func realMouse(_ p: CGPoint, _ mask: UIEvent.ButtonMask, _ keys: UIKeyModifierFlags) {
        if mask.contains(.secondary) && keys.contains(.control) {
            session.releaseKeys()
            return openMenu()
        }
        let (oldX, oldY) = (x, y)
        place(p.x, p.y)
        held = (mask.contains(.primary) ? 1 : 0) | (mask.contains(.secondary) ? 2 : 0) | (mask.contains(.button(3)) ? 4 : 0)
        guard store.relative else { return send() }
        // Without a hold on the pointer, movements end at the edge of the screen.
        let (mx, my) = (Int(((x - oldX) * Double(desktop.w)).rounded()), Int(((y - oldY) * Double(desktop.h)).rounded()))
        if inputOn { session.mouseMove(buttons: held, dx: mx, dy: my, wheel: 0) }
    }

    @objc private func hovered(_ g: UIHoverGestureRecognizer) {
        if g.state == .began || g.state == .changed { realMouse(g.location(in: picture), [], []) }
    }

    private var wheelRest = 0.0

    @objc private func scrolled(_ g: UIPanGestureRecognizer) {
        if g.state == .began { wheelRest = 0 }
        wheelRest += g.translation(in: picture).y / 22
        g.setTranslation(.zero, in: picture)
        let steps = Int(wheelRest)
        wheelRest -= Double(steps)
        if steps != 0 { send(wheel: steps) }
    }

    // Keys that are pressed over and over, for getting into the BIOS

    private var pressing: (name: String, modifiers: Int, key: Int)?
    private var pressed = false
    private var pressTimer: Timer?

    private func keys(_ modifiers: Int, _ key: Int, _ down: Bool) {
        for bit in 0..<8 where modifiers >> bit & 1 != 0 { session.key(0xe0 + bit, down: down) }
        if key != 0 { session.key(key, down: down) }
    }

    func press(_ name: String, _ modifiers: Int, _ key: Int) {
        stopPressing()
        pressing = (name, modifiers, key)
        pressed = false
        pressTimer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
            guard let self else { return }
            self.pressed.toggle()
            self.keys(modifiers, key, self.pressed)
        }
        showNote()
    }

    private func stopPressing() {
        guard let p = pressing else { return }
        pressing = nil
        pressTimer?.invalidate()
        if pressed { keys(p.modifiers, p.key, false) }
        showNote()
    }

    private func letGo() {
        stopPressing()
        keyBar.letGo()
        session.releaseKeys()
        if held != 0 {
            held = 0
            send()
        }
    }

    /// The app is no longer in front, and may not hear of keys that go up.
    @objc private func left() { if !over { letGo() } }

    // Keyboard

    override var canBecomeFirstResponder: Bool { true }
    override var editingInteractionConfiguration: UIEditingInteractionConfiguration { .none }

    func toggleKeyboard() {
        guard inputOn else { return say(t("Input is off. Choose a kind of touch in the menu first.")) }
        if typing.isFirstResponder { hideKeyboard() } else { typing.becomeFirstResponder() }
    }

    func hideKeyboard() {
        keyBar.letGo()
        if typing.isFirstResponder { becomeFirstResponder() }
    }

    @objc private func keyboardMoves(_ n: Notification) {
        guard !over, let info = n.userInfo, let end = info[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
        let open = n.name != UIResponder.keyboardWillHideNotification && typing.isFirstResponder
        // The frame is that of the screen, and the window may be smaller.
        let inside = view.convert(end, from: view.window?.screen.coordinateSpace ?? view)
        keyboardHeight = open ? max(view.bounds.maxY - inside.minY, 0) : 0
        if open != keyboardOpen {
            keyboardOpen = open
            keyboardChanged()
        }
        let time = info[UIResponder.keyboardAnimationDurationUserInfoKey] as? Double ?? 0.25
        view.setNeedsLayout()
        UIView.animate(withDuration: time, delay: 0, options: .beginFromCurrentState) { self.view.layoutIfNeeded() }
    }

    private func keyboardChanged() {
        placed = false
        if keyboardOpen {
            zoomedBefore = port.zoom > 1
            if inputOn && !store.relative && store.touch != .trackpad && !explained {
                explained = true
                say(t("Move the picture with one finger. A tap still goes to the computer."))
            }
        } else if store.touch.isScreen && !zoomedBefore {
            // In these modes, fingers couldn't bring it back to its normal size.
            port.reset()
        }
    }

    private func typed(_ text: String) {
        stopPressing()
        guard inputOn else { return }
        var missing = false
        for c in text.unicodeScalars {
            if let s = Core.stroke(for: c) { keyBar.stroke(s.modifiers, s.key) } else { missing = true }
        }
        if missing { say(t("The AURGA can only type plain English characters.")) }
    }

    private func typedKey(_ modifiers: Int, _ key: Int) {
        stopPressing()
        if inputOn { keyBar.stroke(modifiers, key) }
    }

    func key(_ key: Int, down: Bool) { if inputOn { session.key(key, down: down) } }
    func stroke(_ modifiers: Int, _ key: Int) { if inputOn { session.stroke(modifiers, key) } }

    /// The keys of a connected keyboard go to the computer. iOS gives them the same numbers as USB.
    private func pass(_ presses: Set<UIPress>, _ down: Bool) -> Bool {
        guard !menuOpen, !over else { return false }
        let codes = presses.compactMap { $0.key?.keyCode.rawValue }.filter { (4...0xe7).contains($0) }
        guard !codes.isEmpty else { return false }
        stopPressing()
        codes.forEach { key($0, down: down) }
        return true
    }

    override func pressesBegan(_ p: Set<UIPress>, with e: UIPressesEvent?) { if !pass(p, true) { super.pressesBegan(p, with: e) } }
    override func pressesEnded(_ p: Set<UIPress>, with e: UIPressesEvent?) { if !pass(p, false) { super.pressesEnded(p, with: e) } }
    override func pressesCancelled(_ p: Set<UIPress>, with e: UIPressesEvent?) { if !pass(p, false) { super.pressesCancelled(p, with: e) } }

    func paste() {
        // iOS asks the user whether the app may look.
        guard let text = UIPasteboard.general.string, !text.isEmpty else { return say(t("There's no text on the clipboard.")) }
        switch session.paste(text) {
        case 0: say(t("Pasted."))
        case 1: say(t("The AURGA can't type 1 of the characters."))
        case let n: say(t("The AURGA can't type {n} of the characters.", ["n": n]))
        }
    }

    // Menu

    func openMenu() {
        guard !menuOpen, !over, presentedViewController == nil else { return }
        menuOpen = true
        letGo()
        hideKeyboard()
        let m = MenuView(store: store, to: self, full: full, zoomed: port.zoom > 1, sound: soundOn, input: inputOn, quality: quality)
        let c = UIHostingController(rootView: m)
        c.modalPresentationStyle = .pageSheet
        c.preferredContentSize = CGSize(width: 480, height: 700)
        if let s = c.sheetPresentationController {
            s.detents = [.medium(), .large()]
            s.prefersGrabberVisible = true
            s.prefersEdgeAttachedInCompactHeight = true
            s.widthFollowsPreferredContentSizeWhenEdgeAttached = true
            s.delegate = self
        }
        present(c, animated: true)
    }

    func presentationControllerDidDismiss(_ c: UIPresentationController) {
        menuOpen = false
        becomeFirstResponder()
    }

    /// Does something once the menu is gone.
    func closeMenu(then: @escaping () -> Void = {}) {
        guard menuOpen else { return then() }
        dismiss(animated: true) { [weak self] in
            self?.menuOpen = false
            self?.becomeFirstResponder()
            then()
        }
    }

    func setSound(_ on: Bool) {
        soundOn = on
        sound.muted = !on
        options()
    }

    func setInput(_ on: Bool) {
        letGo()
        inputOn = on
        options()
        view.setNeedsLayout()
    }

    func setQuality(_ q: Int) {
        quality = q
        device.quality = q
        store.save()
        options()
    }

    private func options() { session.setOptions(sound: soundOn, input: inputOn, quality: quality) }

    /// A setting of the picture or the touch has changed.
    func changed() {
        player?.cutBars(store.cutBars)
        logTouch()
        describeTouch()
        view.setNeedsLayout()
    }

    private func logTouch() { Log.line("touch: \(store.touch), relative mouse: \(store.relative)") }

    private func describeTouch() {
        hint.text = store.touch.isScreen
            ? t("Trackpad") + "\n\n" + t("Touches on the picture go to the computer as they are.\nWhile the keyboard is open, they move the picture.\nTap with 3 fingers for the menu.")
            : t("Tap to click, with 2 fingers to right-click\nMove 2 fingers to scroll, pinch to zoom\nHold, then move to drag\nTap twice with 2 fingers for the keyboard\nTap with 3 fingers for the menu")
    }

    func resetZoom() {
        port.reset()
        moveVideo()
    }

    func wake() { model.wake(device, mac: "") { [weak self] in self?.say($0) } }

    func restart() {
        model.sure(t("Restart AURGA"), t("Restart your AURGA? The picture stops for a while, then comes back by itself."), t("Restart")) { [session] in
            Log.line("restarting the AURGA")
            session.restartDevice()
        }
    }

    func disconnect() { model.disconnect() }
}
