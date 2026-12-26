// Capture only the card inside an isolated, offscreen WebKit view.
import AppKit
import WebKit

func fail(_ message: String) -> Never {
	FileHandle.standardError.write(Data("capture: \(message)\n".utf8))
	exit(1)
}

final class Preview: NSObject, WKNavigationDelegate {
	let url: URL
	let output: URL

	init(url: URL, output: URL) {
		self.url = url
		self.output = output
	}

	// Allow the page to fetch its media, but never navigate to a link in the card.
	func webView(_ view: WKWebView, decidePolicyFor action: WKNavigationAction,
		decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
		let target = action.request.url
		let local = target?.scheme == url.scheme && target?.host == url.host && target?.port == url.port
		decisionHandler(local && action.targetFrame?.isMainFrame == true ? .allow : .cancel)
	}

	func webView(_ view: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
		fail("cannot load the local preview: \(error.localizedDescription)")
	}

	func webView(_ view: WKWebView, didFinish navigation: WKNavigation!) {
		measure(view)
	}

	func measure(_ view: WKWebView) {
		view.evaluateJavaScript("""
			(() => {
				if (window.__previewError) return String(window.__previewError);
				if (window.__previewReady !== true) return null;
				const card = document.querySelector('[data-preview-card]');
				if (!card) return 'Missing [data-preview-card] element';
				const {x, y, width, height} = card.getBoundingClientRect();
				return [x, y, width, height];
			})()
			""") { result, error in
			if let error { fail(error.localizedDescription) }
			if let message = result as? String { fail(message) }
			guard let box = result as? [Double], box.count == 4 else {
				DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { self.measure(view) }
				return
			}

			let card = CGRect(x: box[0], y: box[1], width: box[2], height: box[3])
			guard !card.isEmpty else { fail("preview card has no visible area") }
			let crop = card.insetBy(dx: -12, dy: -12).integral
			if crop.maxY > view.bounds.height {
				// Grow only the height so that the same text wrapping is measured again.
				let height = crop.maxY + 64
				guard height <= 16000, height * view.bounds.width <= 16000000 else {
					fail("preview is too tall to capture")
				}
				view.setFrameSize(NSSize(width: view.bounds.width, height: height))
				DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { self.measure(view) }
				return
			}
			guard view.bounds.contains(card) else { fail("preview extends outside the viewport") }
			let settings = WKSnapshotConfiguration()
			settings.rect = crop.intersection(view.bounds)
			view.takeSnapshot(with: settings) { image, error in
				if let error { fail(error.localizedDescription) }
				guard let tiff = image?.tiffRepresentation,
					let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) else {
					fail("could not encode the preview as PNG")
				}
				do { try png.write(to: self.output, options: .atomic) }
				catch { fail("cannot save PNG: \(error.localizedDescription)") }
				print(self.output.path)
				exit(0)
			}
		}
	}
}

let args = CommandLine.arguments
guard (3...4).contains(args.count), let width = Int(args.count == 4 ? args[3] : "1200"),
	(320...2560).contains(width) else {
	fail("usage: swift scripts/preview/capture.swift <local preview URL> <output.png> [width 320–2560]")
}
guard let url = URL(string: args[1]), url.scheme == "http",
	url.host == "127.0.0.1" || url.host == "localhost", url.user == nil, url.password == nil else {
	fail("expected an http://127.0.0.1 or http://localhost preview URL")
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let config = WKWebViewConfiguration()
config.websiteDataStore = .nonPersistent()
let view = WKWebView(frame: NSRect(x: 0, y: 0, width: width, height: 1000), configuration: config)
let preview = Preview(url: url, output: URL(fileURLWithPath: args[2]))
view.navigationDelegate = preview
view.load(URLRequest(url: url))
DispatchQueue.main.asyncAfter(deadline: .now() + 30) { fail("preview did not finish loading in 30 seconds") }
app.run()
