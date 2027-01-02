import AVFoundation
import VideoToolbox

/// Decodes the video of a session and shows it in a layer.
final class VideoPlayer {
    private let session: Session
    private let layer: AVSampleBufferDisplayLayer
    /// Called on the main thread with the size of the pictures.
    private let onSize: (Int, Int) -> Void
    /// Called on the main thread with the part of the picture that holds the desktop.
    private let onDesktop: (Area) -> Void

    private let lock = NSLock()
    private var running = true
    private var counted = (shown: 0, decoding: 0.0)
    private var cutBars: Bool
    private let bars = DispatchQueue(label: "bars", qos: .utility)
    private let ended = DispatchSemaphore(value: 0)

    // Only for the thread that decodes.
    private var decoder: VTDecompressionSession?
    private var format: CMVideoFormatDescription?
    private var sets = Data()
    private var size = (0, 0)
    private var desktop = Area()
    private var steady = 0
    private var nextLook = 0.0
    private var looking = false
    private var failures = 0
    private var asked = 0.0

    init(session: Session, layer: AVSampleBufferDisplayLayer, cutBars: Bool, onSize: @escaping (Int, Int) -> Void, onDesktop: @escaping (Area) -> Void) {
        self.session = session
        self.layer = layer
        self.cutBars = cutBars
        self.onSize = onSize
        self.onDesktop = onDesktop
        let thread = Thread { [self] in
            run()
            ended.signal()
        }
        thread.name = "video"
        thread.qualityOfService = .userInteractive
        thread.start()
    }

    /// Nothing is shown any more once this returns.
    func stop() {
        lock.withLock { running = false }
        ended.wait()
    }

    /// Pictures shown, and the seconds they spent in the decoder.
    var count: (shown: Int, decoding: Double) { lock.withLock { counted } }

    func cutBars(_ on: Bool) { lock.withLock { cutBars = on } }

    private func run() {
        Core.forgetBars()
        session.restartVideo()
        while lock.withLock({ running }) {
            let ended = autoreleasepool { () -> Bool in
                switch session.nextVideo(wait: 50) {
                case .closed: return true
                case .nothing: return false
                case .some(let f):
                    if !f.sets.isEmpty && (f.sets != sets || decoder == nil) { open(f) }
                    decode(f)
                    return false
                }
            }
            if ended { break }
        }
        close()
    }

    private func close() {
        if let decoder { VTDecompressionSessionInvalidate(decoder) }
        decoder = nil
    }

    private func units(_ data: Data) -> [[UInt8]] {
        var all: [[UInt8]] = []
        var rest = [UInt8](data)[...]
        while rest.count >= 4 {
            let n = rest.prefix(4).reduce(0) { $0 << 8 | Int($1) }
            rest = rest.dropFirst(4)
            all.append(Array(rest.prefix(n)))
            rest = rest.dropFirst(n)
        }
        return all
    }

    private func open(_ f: Session.Frame) {
        let all = units(f.sets)
        var new: CMVideoFormatDescription?
        let sizes = all.map(\.count)
        // The sets one after the other, so that there is one place in memory to point into.
        let together = all.flatMap { $0 }
        let status: OSStatus = together.withUnsafeBufferPointer { b in
            var at = 0
            let pointers = sizes.map { n -> UnsafePointer<UInt8> in
                defer { at += n }
                return b.baseAddress! + at
            }
            return f.hevc
                ? CMVideoFormatDescriptionCreateFromHEVCParameterSets(allocator: nil, parameterSetCount: all.count, parameterSetPointers: pointers, parameterSetSizes: sizes, nalUnitHeaderLength: 4, extensions: nil, formatDescriptionOut: &new)
                : CMVideoFormatDescriptionCreateFromH264ParameterSets(allocator: nil, parameterSetCount: all.count, parameterSetPointers: pointers, parameterSetSizes: sizes, nalUnitHeaderLength: 4, formatDescriptionOut: &new)
        }
        Log.line("video: \(f.hevc ? "H.265" : "H.264"), parameter sets \(together.map { String(format: "%02x", $0) }.joined())")
        guard let new else { return Log.line("video: the parameter sets were refused: \(status)") }
        sets = f.sets
        format = new
        if let decoder, VTDecompressionSessionCanAcceptFormatDescription(decoder, formatDescription: new) { return }
        close()
        // Two planes, of which the first is the brightness that the search for black bars needs.
        let pictures: [CFString: Any] = [
            kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
            kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary,
        ]
        let made = VTDecompressionSessionCreate(allocator: nil, formatDescription: new, decoderSpecification: nil, imageBufferAttributes: pictures as CFDictionary, outputCallback: nil, decompressionSessionOut: &decoder)
        guard let decoder else { return Log.line("video: no decoder: \(made)") }
        VTSessionSetProperty(decoder, key: kVTDecompressionPropertyKey_RealTime, value: kCFBooleanTrue)
        var hardware: Unmanaged<CFBoolean>?
        if #available(iOS 17, *) {
            VTSessionCopyProperty(decoder, key: kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder, allocator: nil, valueOut: &hardware)
        }
        Log.line("video: decoder ready, hardware: \(hardware.map { "\(CFBooleanGetValue($0.takeRetainedValue()))" } ?? "unknown")")
    }

    private func decode(_ f: Session.Frame) {
        guard let decoder, let format, !f.picture.isEmpty else { return }
        var block: CMBlockBuffer?
        let n = f.picture.count
        guard CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: n, blockAllocator: nil, customBlockSource: nil, offsetToData: 0, dataLength: n, flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block) == noErr, let block else { return }
        _ = f.picture.withUnsafeBytes { CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: n) }
        var sample: CMSampleBuffer?
        var size = n
        guard CMSampleBufferCreateReady(allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1, sampleTimingEntryCount: 0, sampleTimingArray: nil, sampleSizeEntryCount: 1, sampleSizeArray: &size, sampleBufferOut: &sample) == noErr, let sample else { return }
        let began = CACurrentMediaTime()
        // Without further flags, this returns once the picture is there.
        var result = noErr
        var picture: CVImageBuffer?
        let status = VTDecompressionSessionDecodeFrame(decoder, sampleBuffer: sample, flags: [], infoFlagsOut: nil) { status, _, image, _, _ in
            result = status
            picture = image
        }
        guard status == noErr, result == noErr, let picture else { return failed(status != noErr ? status : result) }
        failures = 0
        let now = CACurrentMediaTime()
        show(picture)
        lock.withLock {
            counted.shown += 1
            counted.decoding += now - began
        }
        look(picture, now)
    }

    private func failed(_ status: OSStatus) {
        failures += 1
        if failures <= 3 || failures % 100 == 0 { Log.line("video: decoding failed: \(status)") }
        // The system takes the decoder away now and then, and a new one begins with a keyframe.
        let now = CACurrentMediaTime()
        guard now - asked > 0.3 else { return }
        asked = now
        close()
        session.restartVideo()
    }

    private func show(_ picture: CVPixelBuffer) {
        let new = (CVPixelBufferGetWidth(picture), CVPixelBufferGetHeight(picture))
        if new != size {
            size = new
            desktop = Area(x: 0, y: 0, w: new.0, h: new.1)
            steady = 0
            bars.async { Core.forgetBars() }
            Log.line("video: \(new.0) x \(new.1)")
            DispatchQueue.main.async { [onSize] in onSize(new.0, new.1) }
        }
        var about: CMVideoFormatDescription?
        CMVideoFormatDescriptionCreateForImageBuffer(allocator: nil, imageBuffer: picture, formatDescriptionOut: &about)
        var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()), decodeTimeStamp: .invalid)
        var sample: CMSampleBuffer?
        guard let about, CMSampleBufferCreateReadyWithImageBuffer(allocator: nil, imageBuffer: picture, formatDescription: about, sampleTiming: &timing, sampleBufferOut: &sample) == noErr, let sample else { return }
        if let all = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true) as? [NSMutableDictionary] {
            all.first?[kCMSampleAttachmentKey_DisplayImmediately] = true
        }
        if layer.status == .failed || layer.requiresFlushToResumeDecoding {
            Log.line("video: the layer starts over: \(layer.error.map { "\($0)" } ?? "no reason")")
            layer.flush()
        }
        layer.enqueue(sample)
    }

    // Black bars

    private func look(_ picture: CVPixelBuffer, _ now: Double) {
        guard now >= nextLook, !lock.withLock({ looking }) else { return }
        // Bars settle after ten looks in a row that agree. After that there is less of a hurry.
        nextLook = now + (steady < 30 ? 0.1 : 0.3)
        steady += 1
        guard lock.withLock({ cutBars }) else {
            bars.async { Core.forgetBars() }
            return found(Area(x: 0, y: 0, w: size.0, h: size.1))
        }
        lock.withLock { looking = true }
        bars.async { [self] in
            CVPixelBufferLockBaseAddress(picture, .readOnly)
            let (w, h) = (CVPixelBufferGetWidth(picture), CVPixelBufferGetHeight(picture))
            var area: Area?
            if let luma = CVPixelBufferGetBaseAddressOfPlane(picture, 0) {
                area = Core.findBars(luma: luma.assumingMemoryBound(to: UInt8.self), stride: CVPixelBufferGetBytesPerRowOfPlane(picture, 0), width: w, height: h, black: 24)
            }
            CVPixelBufferUnlockBaseAddress(picture, .readOnly)
            lock.withLock {
                looking = false
                seen = area
            }
        }
        if let area = lock.withLock({ seen }) { found(area) }
    }

    /// What the latest look found, until the thread that decodes picks it up.
    private var seen: Area?

    private func found(_ a: Area) {
        lock.withLock { seen = nil }
        // It can still be about a picture of another size.
        guard a != desktop, a.w > 0, a.x + a.w <= size.0, a.y + a.h <= size.1 else { return }
        desktop = a
        steady = 0
        Log.line("video: desktop area \(a.x) \(a.y) \(a.w) \(a.h) of \(size)")
        DispatchQueue.main.async { [onDesktop] in onDesktop(a) }
    }
}

/// Plays the sound of a session with as little delay as arrival times allow.
final class SoundPlayer {
    /// Sound collected before playing starts, to ride out uneven arrival.
    private static let start = 0.04
    /// More than this means the sound lags behind the picture, so some is skipped.
    private static let most = 0.12

    /// Samples on their way to the output, which takes them on a thread that must never wait for long.
    private final class Ring {
        private let lock = NSLock()
        private var samples: [Float]
        private var at = 0
        private var count = 0
        private var playing = false
        private let least: Int
        private let most: Int
        private let channels: Int

        init(channels: Int, rate: Int) {
            self.channels = channels
            least = Int(SoundPlayer.start * Double(rate)) * channels
            most = Int(SoundPlayer.most * Double(rate)) * channels
            samples = [Float](repeating: 0, count: most * 2)
        }

        func push(_ bytes: ArraySlice<UInt8>) {
            lock.lock()
            defer { lock.unlock() }
            bytes.withUnsafeBytes { raw in
                for i in 0..<raw.count / 2 {
                    let v = Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))
                    samples[(at + count) % samples.count] = Float(v) / 32768
                    if count < samples.count { count += 1 } else { at = (at + 1) % samples.count }
                }
            }
            if count > most {
                let skip = (count - least) / channels * channels
                at = (at + skip) % samples.count
                count -= skip
            }
        }

        func pull(_ frames: Int, _ to: UnsafeMutableAudioBufferListPointer, silent: Bool) {
            lock.lock()
            defer { lock.unlock() }
            if count >= least { playing = true }
            for f in 0..<frames {
                if count < channels { playing = false }
                for c in 0..<channels {
                    var v: Float = 0
                    if playing {
                        v = samples[at]
                        at = (at + 1) % samples.count
                        count -= 1
                    }
                    if c < to.count { to[c].mData?.assumingMemoryBound(to: Float.self)[f] = silent ? 0 : v }
                }
            }
        }
    }

    private let session: Session
    private let lock = NSLock()
    private var running = true
    private var silent = false
    private let ended = DispatchSemaphore(value: 0)
    /// Everything to do with the engine happens here.
    private let queue = DispatchQueue(label: "sound output")
    private var engine: AVAudioEngine?
    private var format = (channels: 0, rate: 0)
    private var ring: Ring?
    private var watches: [NSObjectProtocol] = []

    var muted: Bool {
        get { lock.withLock { silent } }
        set {
            lock.withLock { silent = newValue }
            // Other apps may play on while this one is silent.
            queue.async { [self] in
                if newValue { close() } else { open() }
            }
        }
    }

    init(session: Session, muted: Bool) {
        self.session = session
        silent = muted
        for name in [AVAudioSession.interruptionNotification, .AVAudioEngineConfigurationChange, AVAudioSession.mediaServicesWereResetNotification] {
            watches.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) { [weak self] n in
                if name == AVAudioSession.interruptionNotification, n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt == AVAudioSession.InterruptionType.began.rawValue { return }
                self?.queue.async { self?.open() }
            })
        }
        let thread = Thread { [self] in
            run()
            ended.signal()
        }
        thread.name = "sound"
        thread.qualityOfService = .userInteractive
        thread.start()
    }

    /// Call it on a thread that may wait, after the session has ended.
    func stop() {
        lock.withLock { running = false }
        ended.wait()
        watches.forEach(NotificationCenter.default.removeObserver)
        queue.sync {
            format = (0, 0)
            close()
        }
    }

    private func run() {
        var data = [UInt8](repeating: 0, count: 1 << 14)
        var odd: [UInt8] = []
        while lock.withLock({ running }) {
            switch session.nextSound(&data, wait: 100) {
            case .closed: return
            case .format(let channels, let rate):
                odd = []
                queue.sync {
                    format = (channels, rate)
                    open()
                }
            case .data(let n):
                guard n > 0, let ring = lock.withLock({ ring }) else { continue }
                // A piece can end in the middle of a frame.
                let all = odd + data[..<n]
                let whole = all.count / (format.channels * 2) * (format.channels * 2)
                ring.push(all[..<whole])
                odd = Array(all[whole...])
            }
        }
    }

    private func close() {
        lock.withLock { ring = nil }
        guard let engine else { return }
        engine.stop()
        self.engine = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func open() {
        let (channels, rate) = format
        engine?.stop()
        engine = nil
        lock.withLock { ring = nil }
        guard (1...2).contains(channels), (8000...192_000).contains(rate), !muted,
              let form = AVAudioFormat(standardFormatWithSampleRate: Double(rate), channels: AVAudioChannelCount(channels)) else { return }
        do {
            let s = AVAudioSession.sharedInstance()
            // Also plays while the phone is set to silent, as video apps do.
            try s.setCategory(.playback, mode: .moviePlayback)
            try? s.setPreferredIOBufferDuration(0.005)
            try s.setActive(true)
            let ring = Ring(channels: channels, rate: rate)
            let e = AVAudioEngine()
            let node = AVAudioSourceNode(format: form) { [weak self] _, _, frames, to in
                ring.pull(Int(frames), UnsafeMutableAudioBufferListPointer(to), silent: self?.silent ?? true)
                return noErr
            }
            e.attach(node)
            e.connect(node, to: e.mainMixerNode, format: form)
            try e.start()
            engine = e
            lock.withLock { self.ring = ring }
            Log.line("sound: \(channels) channels at \(rate) Hz, output at \(s.sampleRate) Hz, buffer \(Int(s.ioBufferDuration * 1000)) ms, delay \(Int(s.outputLatency * 1000)) ms")
        } catch {
            Log.line("sound: could not open the output: \(error)")
        }
    }
}
