import Foundation

enum CoreBridgeError: LocalizedError {
    case failed(String)
    case malformedResponse

    var errorDescription: String? {
        switch self {
        case .failed(let message): return message
        case .malformedResponse: return "CrustyFin core returned a malformed response"
        }
    }
}

enum CoreBridge {
    private static func callSync(_ payload: [String: Any]) throws -> [String: Any] {
        let requestData = try JSONSerialization.data(withJSONObject: payload)
        guard let request = String(data: requestData, encoding: .utf8) else {
            throw CoreBridgeError.malformedResponse
        }
        guard let responsePointer = request.withCString({ crustyfin_mobile_call($0) }) else {
            throw CoreBridgeError.malformedResponse
        }
        defer { crustyfin_mobile_free_string(responsePointer) }
        let response = String(cString: responsePointer)
        guard let responseData = response.data(using: .utf8),
              let object = try JSONSerialization.jsonObject(with: responseData) as? [String: Any] else {
            throw CoreBridgeError.malformedResponse
        }
        guard object["ok"] as? Bool == true else {
            throw CoreBridgeError.failed(object["error"] as? String ?? "CrustyFin core request failed")
        }
        return object["data"] as? [String: Any] ?? [:]
    }

    static func call<T: Decodable>(_ payload: [String: Any], as _: T.Type) async throws -> T {
        try await Task.detached(priority: .userInitiated) {
            let object = try callSync(payload)
            let data = try JSONSerialization.data(withJSONObject: object)
            return try JSONDecoder().decode(T.self, from: data)
        }.value
    }
}
