import Foundation

/// Shared URLSession HTTP helper supporting long receive timeouts (`120-180s`) for AI vision/PDF.
enum HttpTransport {
    static func send(
        method: String,
        url urlString: String,
        headers: [(String, String)],
        body: Data?,
        timeoutSec: TimeInterval = 180,
        completion: @escaping (Int, Data?, Error?) -> Void
    ) {
        guard let url = URL(string: urlString) else {
            completion(0, nil, NSError(domain: "zGo.Http", code: -1, userInfo: [NSLocalizedDescriptionKey: "URL không hợp lệ"]))
            return
        }
        var req = URLRequest(url: url)
        req.httpMethod = method
        req.timeoutInterval = max(3.0, timeoutSec)
        for (k, v) in headers {
            req.setValue(v, forHTTPHeaderField: k)
        }
        req.httpBody = body
        URLSession.shared.dataTask(with: req) { data, resp, err in
            let code = (resp as? HTTPURLResponse)?.statusCode ?? 0
            completion(code, data, err)
        }.resume()
    }
}
