import Foundation

/// The tests' Resources folder. On the Mac it's inside the bundle's
/// resources (Contents/Resources/Resources); on Linux, Foundation takes a
/// bundle's top-level Resources folder to be its resources, so it's that.
let testResources: URL = {
    let resources = Bundle.module.resourceURL!
    let nested = resources.appendingPathComponent("Resources", isDirectory: true)
    return FileManager.default.fileExists(atPath: nested.path) ? nested : resources
}()

/// Loads a file from the test bundle's Resources folder.
func testResource(_ path: String) throws -> [UInt8] {
    let url = testResources.appendingPathComponent(path)
    return try [UInt8](Data(contentsOf: url))
}
