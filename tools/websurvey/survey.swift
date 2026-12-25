import AppKit
import WebKit
import Vision
// Opens pages in WebKit as NyX does, and compares what `assets/page.js` reads of
// each with what is on the screen and with what the page can be pressed at.
//   survey BEFORE.js,AFTER.js PAGES OUT.json AT-ONCE
let A = CommandLine.arguments
let folder = URL(fileURLWithPath: A[0]).deletingLastPathComponent().path + "/"
let read = { (f: String) in try! String(contentsOfFile: f, encoding: .utf8) }
let hook = "  Object.defineProperty(globalThis, '__nyx', {"
let probed = { (f: String) -> String in let s = read(f); precondition(s.contains(hook)); return s.replacingOccurrences(of: hook, with: "  Object.defineProperty(globalThis, '__probe', { value: { has: (el) => numbers.has(el) } });\n" + hook) }
let js = probed(String(A[1].split(separator: ",").last!)), oldJs = probed(String(A[1].split(separator: ",").first!))
let pageHook = read(folder + "hook.js"), judge = read(folder + "judge.js"), at = read(folder + "at.js")
let size = NSSize(width: 1280, height: 860)
final class H: NSObject, WKScriptMessageHandler { func userContentController(_ c: WKUserContentController, didReceive m: WKScriptMessage) {} }
let world = WKContentWorld.world(name: "NyX"), oldWorld = WKContentWorld.world(name: "NyX before")
let app = NSApplication.shared; app.setActivationPolicy(.prohibited)
func ms(_ t: ContinuousClock.Instant) -> Double { let d = ContinuousClock.now - t; return Double(d.components.seconds) * 1000 + Double(d.components.attoseconds) / 1e15 }
func norm(_ s: String) -> [Character] { Array(s.precomposedStringWithCompatibilityMapping.lowercased().filter { $0.isLetter || $0.isNumber }) }
func grams(_ s: [Character], _ n: Int) -> Set<String> { s.count < n ? [String(s)] : Set((0...(s.count - n)).map { String(s[$0..<($0 + n)]) }) }
func ocr(_ image: CGImage) -> [(String, CGRect, Float)] {
  let r = VNRecognizeTextRequest(); r.recognitionLevel = .accurate; r.recognitionLanguages = ["en-US", "ja-JP", "vi-VT"]; r.automaticallyDetectsLanguage = true
  try? VNImageRequestHandler(cgImage: image).perform([r])
  return (r.results ?? []).compactMap { o in o.topCandidates(1).first.map { ($0.string, o.boundingBox, $0.confidence) } }
}
@MainActor final class One { let url: String; let view: WKWebView; let win: NSWindow
  init(_ url: String) { self.url = url
    let c = WKWebViewConfiguration(); c.websiteDataStore = .nonPersistent(); c.applicationNameForUserAgent = "Version/26.0 Safari/605.1.15"
    c.userContentController.add(H(), contentWorld: world, name: "nyx")
    c.userContentController.add(H(), contentWorld: oldWorld, name: "nyx")
    c.userContentController.addUserScript(WKUserScript(source: oldJs, injectionTime: .atDocumentStart, forMainFrameOnly: true, in: oldWorld))
    c.userContentController.addUserScript(WKUserScript(source: js, injectionTime: .atDocumentStart, forMainFrameOnly: true, in: world))
    c.userContentController.addUserScript(WKUserScript(source: pageHook, injectionTime: .atDocumentStart, forMainFrameOnly: true, in: .page))
    win = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless], backing: .buffered, defer: false)
    view = WKWebView(frame: NSRect(origin: .zero, size: size), configuration: c); win.contentView = view
    if url.hasPrefix("file:") { view.loadFileURL(URL(string: url)!, allowingReadAccessTo: URL(fileURLWithPath: "/private/tmp")) } else { view.load(URLRequest(url: URL(string: url)!)) } }
  func eval(_ s: String, _ w: WKContentWorld = world) async -> Any? { try? await view.evaluateJavaScript(s, contentWorld: w) }
  func measure() async -> [String: Any] {
    var out: [String: Any] = ["url": url]
    _ = await eval("globalThis.__tagAll?.()", .page)
    var was: [Double] = []; var before = ""
    for _ in 0..<5 { let t = ContinuousClock.now; let r = await eval("globalThis.__nyx?.snapshot(1)", oldWorld) as? String; was.append(ms(t))
      before = r.flatMap { (try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any])?["text"] as? String } ?? "" }
    out["old_ms"] = was.sorted()[2]; out["old_chars"] = before.count
    if let j = await eval(judge, oldWorld) as? String { out["old_judge"] = try? JSONSerialization.jsonObject(with: Data(j.utf8)) }
    let bare = try! NSRegularExpression(pattern: "\\[e[0-9]+\\]"); out["old_bare"] = bare.numberOfMatches(in: before, range: NSRange(before.startIndex..., in: before))
    var times: [Double] = []; var snap: [String: Any] = [:]
    for _ in 0..<5 { let t = ContinuousClock.now; let r = await eval("globalThis.__nyx?.snapshot(1)") as? String; times.append(ms(t))
      snap = r.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] } ?? [:] }
    let text = snap["text"] as? String ?? ""
    out["bare"] = bare.numberOfMatches(in: text, range: NSRange(text.startIndex..., in: text))
    out["title"] = snap["title"]; out["chars"] = text.count; out["read_ms"] = times.sorted()[2]; out["error"] = snap["error"]
    out["wordless"] = snap["wordless"] is [String: Any]
    if let j = await eval(judge) as? String { out["judge"] = try? JSONSerialization.jsonObject(with: Data(j.utf8)) }
    let conf = WKSnapshotConfiguration(); var shots: [Double] = []; var image: NSImage?
    for _ in 0..<3 { let t = ContinuousClock.now; image = try? await view.takeSnapshot(configuration: conf); shots.append(ms(t)) }
    out["shot_ms"] = shots.sorted()[1]
    guard let cg = image?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return out }
    let t = ContinuousClock.now; let lines = await Task.detached { ocr(cg) }.value; out["ocr_ms"] = ms(t)
    let have = grams(norm(text + " " + (snap["title"] as? String ?? "")), 3), have2 = grams(norm(text), 2)
    var lost: [(String, CGRect)] = []; var total = 0, known = 0, letters = 0, lettersKnown = 0
    for (s, b, sure) in lines { let n = norm(s); if n.count < 3 || sure < 0.4 { continue }
      let g = grams(n, n.count < 6 ? 2 : 3), h = n.count < 6 ? have2 : have
      let part = Double(g.filter { h.contains($0) }.count) / Double(g.count)
      total += 1; letters += n.count; if part >= 0.6 { known += 1; lettersKnown += n.count } else { lost.append((s, b)) } }
    out["seen_lines"] = total; out["seen_known"] = known; out["letters"] = letters; out["letters_known"] = lettersKnown
    let pts = lost.map { "[\(Int($0.1.midX * size.width)),\(Int((1 - $0.1.midY) * size.height))]" }.joined(separator: ",")
    if !lost.isEmpty, let j = await eval("(\(at))([\(pts)])") as? String, let w = try? JSONSerialization.jsonObject(with: Data(j.utf8)) as? [String] {
      out["lost"] = zip(lost, w).map { ["text": $0.0, "on": $1, "x": Int($0.1.midX * size.width), "y": Int((1 - $0.1.midY) * size.height)] as [String: Any] } }
    return out }
}
Task { @MainActor in
  let urls = read(A[2]).split(separator: "\n").map(String.init).filter { !$0.hasPrefix("#") }
  var all: [[String: Any]] = []; let many = Int(A[4])!
  for from in stride(from: 0, to: urls.count, by: many) {
    let ones = urls[from..<min(from + many, urls.count)].map { One($0) }
    let began = ContinuousClock.now
    try? await Task.sleep(nanoseconds: 2_500_000_000)
    while ones.contains(where: { $0.view.isLoading }) && ms(began) < 9000 { try? await Task.sleep(nanoseconds: 100_000_000) }
    try? await Task.sleep(nanoseconds: 2_000_000_000)
    for one in ones { all.append(await one.measure()); one.view.stopLoading() }
  }
  try! JSONSerialization.data(withJSONObject: all, options: [.sortedKeys, .prettyPrinted]).write(to: URL(fileURLWithPath: A[3]))
  exit(0)
}
DispatchQueue.main.asyncAfter(deadline: .now() + 150) { print("time is up"); exit(1) }
app.run()
