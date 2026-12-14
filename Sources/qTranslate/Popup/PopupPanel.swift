import AppKit
import SwiftUI

/// Floating, non-activating panel shown next to the mouse pointer.
/// It never steals focus from the app the user is reading in.
final class PopupPanel: NSPanel, NSWindowDelegate {
    /// Top-left corner the panel stays pinned to while its content grows.
    private var anchor: NSPoint = .zero
    private var clickMonitor: Any?
    var onClose: (() -> Void)?

    init() {
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: 560, height: 160),
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        isFloatingPanel = true
        level = .floating
        hidesOnDeactivate = false
        isMovableByWindowBackground = true
        backgroundColor = .clear
        isOpaque = false
        hasShadow = false // the glass view draws its own shadow (see shadowInset); a window shadow shows square corners
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        isReleasedWhenClosed = false
        delegate = self
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    static let cornerRadius: CGFloat = 22
    /// Transparent margin around the glass so its shadow can fade out inside the
    /// window instead of being clipped into square corners by the window bounds.
    static let shadowInset: CGFloat = 28

    /// Margin between the window frame and the visible panel (0 without glass).
    private var inset: CGFloat = 0

    private var hosting: NSViewController?
    private var sizeObservation: NSKeyValueObservation?

    func show<Content: View>(_ view: Content, near point: NSPoint) {
        let hosting = NSHostingController(rootView: view)
        hosting.sizingOptions = [.preferredContentSize]
        hosting.view.wantsLayer = true
        hosting.view.layer?.backgroundColor = NSColor.clear.cgColor
        // Clip the SwiftUI layer to the rounded shape so nothing square shows at the corners.
        hosting.view.layer?.cornerRadius = Self.cornerRadius
        hosting.view.layer?.cornerCurve = .continuous
        hosting.view.layer?.masksToBounds = true
        self.hosting = hosting

        // Real Liquid Glass at the window level on macOS 26+; SwiftUI draws a
        // material fallback itself on older systems.
        if #available(macOS 26.0, *) {
            let glass = NSGlassEffectView()
            glass.style = .regular
            glass.cornerRadius = Self.cornerRadius
            glass.contentView = hosting.view

            inset = Self.shadowInset
            let container = NSView(frame: NSRect(origin: .zero, size: paddedSize(hosting.view.fittingSize)))
            container.wantsLayer = true
            container.layer?.backgroundColor = NSColor.clear.cgColor
            glass.frame = container.bounds.insetBy(dx: inset, dy: inset)
            glass.autoresizingMask = [.width, .height]
            container.addSubview(glass)
            contentView = container
        } else {
            inset = 0
            contentView = hosting.view
        }

        let size = paddedSize(hosting.view.fittingSize)
        anchor = clampedAnchor(for: NSPoint(x: point.x - 16 - inset, y: point.y - 14 + inset), size: size)
        setContentSize(size)
        setFrameTopLeftPoint(anchor)

        // Grow/shrink with the SwiftUI content (streamed text).
        sizeObservation = hosting.observe(\.preferredContentSize, options: [.new]) { [weak self] controller, _ in
            let contentSize = controller.preferredContentSize
            DispatchQueue.main.async {
                guard let self, contentSize.width > 0, contentSize.height > 0 else { return }
                let newSize = self.paddedSize(contentSize)
                guard self.frame.size != newSize else { return }
                self.setContentSize(newSize)
            }
        }

        orderFrontRegardless()
        makeKey()
        installClickOutsideMonitor()
    }

    func dismiss() {
        if let clickMonitor { NSEvent.removeMonitor(clickMonitor) }
        clickMonitor = nil
        sizeObservation = nil
        orderOut(nil)
        contentView = nil
        hosting = nil
        onClose?()
    }

    /// Esc closes the panel.
    override func cancelOperation(_ sender: Any?) {
        dismiss()
    }

    // Keep the top-left corner fixed as streamed text grows the content.
    func windowDidResize(_ notification: Notification) {
        let adjusted = clampedAnchor(for: anchor, size: frame.size)
        if adjusted != anchor { anchor = adjusted }
        if frame.origin != NSPoint(x: anchor.x, y: anchor.y - frame.height) {
            setFrameTopLeftPoint(anchor)
        }
    }

    func windowDidMove(_ notification: Notification) {
        // User dragged the panel: remember the new top-left.
        anchor = NSPoint(x: frame.minX, y: frame.maxY)
    }

    private func paddedSize(_ size: NSSize) -> NSSize {
        NSSize(width: size.width + inset * 2, height: size.height + inset * 2)
    }

    private func clampedAnchor(for point: NSPoint, size: NSSize) -> NSPoint {
        let screen = NSScreen.screens.first { NSMouseInRect(point, $0.frame, false) } ?? NSScreen.main
        guard let visible = screen?.visibleFrame else { return point }
        // Keep the visible panel 8pt from the screen edge; only its shadow may go past.
        let margin: CGFloat = 8 - inset
        var x = point.x
        var top = point.y
        x = min(max(x, visible.minX + margin), visible.maxX - size.width - margin)
        // If it would run off the bottom, push it up just enough to fit.
        top = max(top, visible.minY + margin + size.height)
        top = min(top, visible.maxY - margin)
        return NSPoint(x: x, y: top)
    }

    private func installClickOutsideMonitor() {
        if let clickMonitor { NSEvent.removeMonitor(clickMonitor) }
        // Global monitors only fire for clicks in other apps, i.e. outside this panel.
        clickMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            self?.dismiss()
        }
    }
}
