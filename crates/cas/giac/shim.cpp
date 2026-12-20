// C ABI over Giac for Rust (ADR-0004). One context for the program, one evaluation at a time
// (each call sets the angle mode on the shared context); exceptions never cross the boundary. GPL-3.0-or-later, like Giac.
#include <giac/config.h>
#include <giac/giac.h>

#include <cstdlib>
#include <cstring>
#include <exception>
#include <mutex>
#include <string>

using namespace giac;

static context *ctx() {
    static context *c = new context;
    return c;
}

static char *dup(const std::string &s) {
    char *p = static_cast<char *>(std::malloc(s.size() + 1));
    if (p) std::memcpy(p, s.c_str(), s.size() + 1);
    return p;
}

extern "C" char *prisme_giac_eval(const char *input, int degrees, int approx, int *is_error) {
    *is_error = 0;
    static std::mutex lock;
    std::lock_guard<std::mutex> guard(lock);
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
