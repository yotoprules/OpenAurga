import Foundation

/// The texts in the user's language. The code holds the English ones, and the translations are in the folder `lang`.
/// `tools/translations.py` finds every text that is given to `t` or `mark`.
enum Words {
    private static var own: [String: String] = [:]
    /// The code of the language in use.
    private(set) static var code = "en"

    static var mirrored: Bool { code == "ar" }

    /// Uses the language with the code `choice`, or if it is empty, the first one that fits the system's.
    static func use(_ choice: String) {
        let all = Core.language(choice, Locale.preferredLanguages)
        code = all.first ?? "en"
        own = Dictionary(pairs(all.dropFirst()), uniquingKeysWith: { $1 })
    }

    static func find(_ text: String) -> String { own[text] ?? text }
}

func pairs<S: Sequence>(_ all: S) -> [(S.Element, S.Element)] {
    var found: [(S.Element, S.Element)] = []
    var it = all.makeIterator()
    while let a = it.next(), let b = it.next() { found.append((a, b)) }
    return found
}

/// The text in the user's language. Each `{name}` in it becomes the value that comes with that name.
func t(_ text: String, _ with: KeyValuePairs<String, Any> = [:]) -> String {
    let found = Words.find(text)
    return with.isEmpty ? found : filled(found, with)
}

/// All at once, so that a value that looks like a blank stays as it is.
func filled(_ text: String, _ with: KeyValuePairs<String, Any>) -> String {
    var out = ""
    var rest = Substring(text)
    while let open = rest.firstIndex(of: "{") {
        out += rest[..<open]
        rest = rest[open...]
        guard let close = rest.firstIndex(of: "}") else { break }
        let name = rest[rest.index(after: open)..<close]
        let end = rest.index(after: close)
        if let value = with.first(where: { $0.key == name })?.value { out += "\(value)" } else { out += rest[..<end] }
        rest = rest[end...]
    }
    return out + rest
}

/// Marks a text that is given to `t` later.
func mark(_ text: String) -> String { text }

/// For a reason in the middle of a sentence.
func withoutDot(_ text: String) -> String {
    var text = text
    while let last = text.last, ".。।".contains(last) { text.removeLast() }
    return text
}
