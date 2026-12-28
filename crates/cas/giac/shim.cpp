// C ABI over Giac for Rust (ADR-0004). One context for the program, one evaluation at a time
// (each call sets the angle mode on the shared context); exceptions never cross the boundary.
// What Giac logs while evaluating (its log stream: "Warning : using implicit multiplication
// for ...") is captured and handed back with the result, never written to stderr: on the
// calculator stderr must stay quiet (see prisme_hal_linux::logfwd). GPL-3.0-or-later, like Giac.
#include <giac/config.h>
#include <giac/giac.h>

#include <cstdlib>
#include <cstring>
#include <exception>
#include <mutex>
#include <sstream>
#include <string>

using namespace giac;

// Giac's log stream, for this context and the global one (used where Giac has no context).
static std::ostringstream &log_text() {
    static std::ostringstream s;
    return s;
}

static context *ctx() {
    static context *c = [] {
        context *c = new context;
        static my_ostream log(log_text().rdbuf());
        logptr(&log, c);
        logptr(&log, nullptr);
        return c;
    }();
    return c;
}

static char *dup(const std::string &s) {
    char *p = static_cast<char *>(std::malloc(s.size() + 1));
    if (p) std::memcpy(p, s.c_str(), s.size() + 1);
    return p;
}

// What Giac logged during the last evaluation (malloc'd, or null if nothing), then forgotten.
static char *take_log() {
    std::string s = log_text().str();
    log_text().str(std::string());
    log_text().clear();
    return s.empty() ? nullptr : dup(s);
}

static char *eval_one(const char *input, int degrees, int approx, int *is_error);

extern "C" char *prisme_giac_eval(const char *input, int degrees, int approx, int *is_error, char **log) {
    *is_error = 0;
    *log = nullptr;
    static std::mutex lock;
    std::lock_guard<std::mutex> guard(lock);
    take_log();
    char *out = eval_one(input, degrees, approx, is_error);
    *log = take_log();
    return out;
}

static char *eval_one(const char *input, int degrees, int approx, int *is_error) {
    try {
        context *c = ctx();
        angle_radian(!degrees, c);
        gen g(std::string(input), c);
        g = eval(g, 1, c);
        if (approx) g = evalf(g, 1, c);
        // Giac reports most errors as a string result rather than an exception.
        if (g.type == _STRNG && g.subtype == -1) {
            *is_error = 1;
            return dup(*g._STRNGptr);
        }
        return dup(g.print(c));
    } catch (const std::exception &e) {
        *is_error = 1;
        return dup(e.what());
    } catch (...) {
        *is_error = 1;
        return dup("Giac error");
    }
}

extern "C" void prisme_giac_free(char *p) { std::free(p); }

extern "C" const char *prisme_giac_version() {
#ifdef VERSION
    return VERSION;
#else
    return "unknown";
#endif
}
