// Helper for scripts/screenshots.sh, compiled by it with swiftc.
//   screenshot-tool <pid>    prints the CGWindowID of the frontmost normal window of <pid>
// Reading window ids and bounds needs no Screen Recording permission.

import CoreGraphics
import Foundation

guard CommandLine.arguments.count == 2, let pid = Int(CommandLine.arguments[1]) else { exit(2) }
let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
let windows = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] ?? []

func area(_ window: [String: Any]) -> CGFloat {
    guard let dict = window[kCGWindowBounds as String] as? NSDictionary,
          let rect = CGRect(dictionaryRepresentation: dict) else { return 0 }
    return rect.width * rect.height
}

// The list is ordered from front to back.
let front = windows.first {
    ($0[kCGWindowOwnerPID as String] as? Int) == pid && ($0[kCGWindowLayer as String] as? Int) == 0 && area($0) > 100_000
}
guard let id = front?[kCGWindowNumber as String] as? Int else { exit(1) }
print(id)
