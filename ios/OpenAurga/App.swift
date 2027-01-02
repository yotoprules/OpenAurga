import SwiftUI
import UIKit

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ app: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        Log.open()
        let d = UIDevice.current
        Log.line("OpenAurga \(Net.version), \(d.systemName) \(d.systemVersion), \(AppDelegate.machine)")
        return true
    }

    func application(_ app: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let c = UISceneConfiguration(name: nil, sessionRole: session.role)
        c.delegateClass = SceneDelegate.self
        return c
    }

    /// Such as iPhone11,2.
    private static var machine: String {
        var s = utsname()
        uname(&s)
        return withUnsafeBytes(of: &s.machine) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
    }
}

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private var model: AppModel?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let w = UIWindow(windowScene: scene)
        let m = AppModel()
        model = m
        w.rootViewController = RootController(model: m)
        window = w
        w.makeKeyAndVisible()
    }

    func sceneWillEnterForeground(_ scene: UIScene) { model?.start() }
    func sceneDidEnterBackground(_ scene: UIScene) { model?.stop() }
}

/// Shows the device list and its other pages, or the picture of a connected computer.
final class RootController: UIViewController {
    let model: AppModel
    private var shown: UIViewController?

    init(model: AppModel) {
        self.model = model
        super.init(nibName: nil, bundle: nil)
        model.root = self
    }

    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        NotificationCenter.default.addObserver(self, selector: #selector(held), name: UIDevice.orientationDidChangeNotification, object: nil)
        show(nil)
    }

    /// Takes the colours and the direction of the language that fit the settings.
    func useLook() {
        guard let window = view.window ?? viewIfLoaded?.window else { return }
        window.overrideUserInterfaceStyle = [.system: .unspecified, .light: .light, .dark: .dark][model.store.theme]!
        window.tintColor = .accent
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        useLook()
    }

    /// Shows this, or the pages outside of a connection.
    func show(_ screen: SessionController?) {
        let new = screen ?? UIHostingController(rootView: HomeView(model: model, store: model.store))
        if let shown {
            shown.willMove(toParent: nil)
            shown.view.removeFromSuperview()
            shown.removeFromParent()
        }
        addChild(new)
        new.view.frame = view.bounds
        new.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(new.view)
        new.didMove(toParent: self)
        shown = new
        if screen == nil { turn(to: nil) }
        update()
    }

    /// Call it after something changed that the system asks the shown screen about.
    func update() {
        setNeedsStatusBarAppearanceUpdate()
        setNeedsUpdateOfHomeIndicatorAutoHidden()
        setNeedsUpdateOfScreenEdgesDeferringSystemGestures()
    }

    override var childForStatusBarHidden: UIViewController? { shown }
    override var childForStatusBarStyle: UIViewController? { shown }
    override var childForHomeIndicatorAutoHidden: UIViewController? { shown }
    override var childForScreenEdgesDeferringSystemGestures: UIViewController? { shown }

    // Turning the picture

    private var wanted: UIInterfaceOrientationMask?

    override var supportedInterfaceOrientations: UIInterfaceOrientationMask {
        wanted ?? (traitCollection.userInterfaceIdiom == .pad ? .all : .allButUpsideDown)
    }

    /// Turns the picture whichever way the device is held, until it is held that way too.
    func turn(to orientations: UIInterfaceOrientationMask?) {
        guard orientations != wanted else { return }
        wanted = orientations
        let d = UIDevice.current
        if orientations == nil { d.endGeneratingDeviceOrientationNotifications() } else { d.beginGeneratingDeviceOrientationNotifications() }
        setNeedsUpdateOfSupportedInterfaceOrientations()
        guard let orientations else { return }
        view.window?.windowScene?.requestGeometryUpdate(.iOS(interfaceOrientations: orientations)) { Log.line("turning: \($0)") }
    }

    /// With the rotation lock on, the system doesn't tell, so the picture stays as the user asked for it.
    @objc private func held() {
        let o = UIDevice.current.orientation
        if wanted == .landscape && o.isLandscape || wanted == .portrait && o == .portrait { turn(to: nil) }
    }
}

extension UIColor {
    private static func pair(_ light: Int, _ dark: Int) -> UIColor {
        UIColor { t in
            let c = t.userInterfaceStyle == .dark ? dark : light
            return UIColor(red: CGFloat(c >> 16 & 255) / 255, green: CGFloat(c >> 8 & 255) / 255, blue: CGFloat(c & 255) / 255, alpha: 1)
        }
    }

    /// The colours of the other OpenAurga apps.
    static let accent = pair(0x4a52c8, 0x8a92ff)
    static let fill = pair(0x4a52c8, 0x5a63d8)
    static let good = pair(0x1b7a43, 0x5fd08c)
    static let bad = pair(0xb3262e, 0xff8c90)
}

extension Color {
    static let accent = Color(uiColor: .accent)
    static let fill = Color(uiColor: .fill)
    static let good = Color(uiColor: .good)
    static let bad = Color(uiColor: .bad)
}
