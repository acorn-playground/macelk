import CElk

/// A TV: turns the ULA's output into frames. (core/src/video/tv_output.rs)
public final class TVOutput {
    let core: OpaquePointer

    public static let width = Int(elk_tv_width())
    public static let height = Int(elk_tv_height())

    public init() {
        core = elk_tv_new()
    }

    deinit {
        elk_tv_free(core)
    }

    /// Counts whole frames.
    public var frameCount: Int { Int(elk_tv_frame_count(core)) }

    /// The last whole frame: 0xAARRGGBB pixels, `width` x `height`.
    public var lastFrame: [UInt32] { frame(current: false) }

    /// The frame being drawn, with what's left of the last below the beam.
    public var currentFrame: [UInt32] { frame(current: true) }

    private func frame(current: Bool) -> [UInt32] {
        let size = Self.width * Self.height
        return [UInt32](unsafeUninitializedCapacity: size) { buffer, used in
            elk_tv_copy_frame(core, current, buffer.baseAddress!)
            used = size
        }
    }
}
