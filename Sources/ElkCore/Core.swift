// The way across to the core, which is Rust (core/, behind ffi/include/
// elk.h): bytes, text and property lists.

import CElk
import Foundation

/// Takes bytes the core has given; nil if there's nothing.
func take(_ bytes: elk_bytes) -> [UInt8]? {
    guard let data = bytes.data else { return nil }
    defer { elk_bytes_free(bytes) }
    return [UInt8](UnsafeBufferPointer(start: data, count: bytes.length))
}

func takeText(_ bytes: elk_bytes) -> String? {
    guard let data = bytes.data else { return nil }
    defer { elk_bytes_free(bytes) }
    return String(decoding: UnsafeBufferPointer(start: data, count: bytes.length), as: UTF8.self)
}

func takeData(_ bytes: elk_bytes) -> Data? {
    guard let data = bytes.data else { return nil }
    defer { elk_bytes_free(bytes) }
    return Data(bytes: data, count: bytes.length)
}

/// Takes a value the core has encoded as a property list.
func take<T: Decodable>(_ type: T.Type, _ bytes: elk_bytes) -> T {
    guard let data = takeData(bytes) else { preconditionFailure("the core gave no \(type)") }
    do {
        return try PropertyListDecoder().decode(type, from: data)
    } catch {
        preconditionFailure("the core's \(type) can't be read: \(error)")
    }
}

/// Gives the core a value, as a property list.
func give<T: Encodable, Result>(_ value: T, _ body: (UnsafePointer<UInt8>, Int) -> Result) -> Result {
    let encoder = PropertyListEncoder()
    encoder.outputFormat = .binary
    guard let data = try? encoder.encode(value) else { preconditionFailure("\(T.self) can't be encoded") }
    return data.withUnsafeBytes { body($0.bindMemory(to: UInt8.self).baseAddress!, $0.count) }
}

/// Gives the core text, as UTF-8.
func give<Result>(_ text: String, _ body: (UnsafePointer<UInt8>?, Int) -> Result) -> Result {
    var text = text
    return text.withUTF8 { body($0.baseAddress, $0.count) }
}

/// Calls the core with somewhere for it to put an error, and gives back what
/// it put there.
func withError<Result>(_ body: (UnsafeMutablePointer<elk_bytes>) -> Result) -> (Result, error: String) {
    var error = elk_bytes(data: nil, length: 0)
    let result = body(&error)
    return (result, takeText(error) ?? "")
}

/// Now, for a machine with a clock.
func now() -> elk_date {
    let c = Calendar.current.dateComponents([.year, .month, .day, .weekday, .hour, .minute, .second], from: Date())
    func value(_ part: Int?, _ otherwise: Int64) -> Int64 { part.map(Int64.init) ?? otherwise }
    return elk_date(year: value(c.year, 1978), month: value(c.month, 1), day: value(c.day, 1), weekday: value(c.weekday, 1),
                    hour: value(c.hour, 0), minute: value(c.minute, 0), second: value(c.second, 0))
}

func hexDigits(_ value: UInt16, _ digits: Int) -> String {
    let text = String(value, radix: 16, uppercase: true)
    return String(repeating: "0", count: max(0, digits - text.count)) + text
}
