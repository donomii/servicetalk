package main

import (
	"crypto/subtle"
	"fmt"
	"net"
	"net/http"
	"net/url"
	"os"
	"strconv"
	"strings"
	"time"
)

const (
	defaultBindHost         = "127.0.0.1"
	bindHostVar             = "SMT_BIND"
	httpServerBindVar       = "SMT_HTTP_BIND"
	authTokenVar            = "SMT_AUTH_TOKEN"
	serverReadHeaderTimeout = 10 * time.Second
	serverIdleTimeout       = 120 * time.Second
)

// resolveListenAddr resolves the listen host and TCP address from an explicit
// --bind/--listen flag, SMT_BIND env var, or the safe loopback default (127.0.0.1).
// If bind already specifies a host:port (e.g. "0.0.0.0:9000" or ":9000"), it is
// used directly; otherwise port is joined with bind.
func resolveListenAddr(bind string, port int) (bindHost string, addr string) {
	b := strings.TrimSpace(bind)
	if b == "" {
		b = strings.TrimSpace(os.Getenv(bindHostVar))
	}
	if b == "" {
		b = defaultBindHost
	}
	if host, p, err := net.SplitHostPort(b); err == nil && p != "" {
		return host, b
	}
	return b, net.JoinHostPort(b, strconv.Itoa(port))
}

func defaultHttpServerBindHost() string {
	if b := strings.TrimSpace(os.Getenv(httpServerBindVar)); b != "" {
		return b
	}
	if b := strings.TrimSpace(os.Getenv(bindHostVar)); b != "" {
		return b
	}
	return defaultBindHost
}

// isLoopbackHost reports whether host refers to a loopback address
// ("localhost", 127.0.0.0/8, or ::1). Wildcards ("", "0.0.0.0", "::") return false.
func isLoopbackHost(host string) bool {
	h := strings.Trim(strings.TrimSpace(host), "[]")
	if h == "" {
		return false
	}
	if strings.EqualFold(h, "localhost") {
		return true
	}
	ip := net.ParseIP(h)
	return ip != nil && ip.IsLoopback()
}

func authToken() string {
	return os.Getenv(authTokenVar)
}

func warnIfUnauthenticatedNonLoopback(role, bindHost, token string) {
	if !isLoopbackHost(bindHost) && token == "" {
		fmt.Fprintf(os.Stderr, "[%s] WARNING: listening on non-loopback address %q without %s set; HTTP endpoints are unauthenticated!\n", role, bindHost, authTokenVar)
	}
}

func bearerTokenMatch(headerVal, expected string) bool {
	parts := strings.SplitN(strings.TrimSpace(headerVal), " ", 2)
	if len(parts) != 2 || !strings.EqualFold(parts[0], "Bearer") {
		return false
	}
	got := strings.TrimSpace(parts[1])
	if got == "" {
		return false
	}
	return subtle.ConstantTimeCompare([]byte(got), []byte(expected)) == 1
}

var mutatingEndpoints = []string{
	"/eval",
	"/message",
	"/spawn",
	"/source",
	"/refactor",
	"/interaction",
	"/session",
	"/shutdown",
	"/mcp",
}

func isMutatingEndpoint(path string) bool {
	for _, ep := range mutatingEndpoints {
		if path == ep || strings.HasPrefix(path, ep+"/") {
			return true
		}
	}
	return false
}

func splitHostAndPort(hostport, defaultPort string) (string, string) {
	if h, p, err := net.SplitHostPort(hostport); err == nil {
		if p == "" {
			p = defaultPort
		}
		return strings.Trim(h, "[]"), p
	}
	return strings.Trim(hostport, "[]"), defaultPort
}

// isAllowedOrigin returns true when the request has no Origin header, or when
// Origin matches the request Host (including loopback aliases on the same port).
func isAllowedOrigin(origin, reqHost string) bool {
	origin = strings.TrimSpace(origin)
	if origin == "" {
		return true
	}
	if strings.EqualFold(origin, "null") {
		return false
	}
	u, err := url.Parse(origin)
	if err != nil || (u.Scheme != "http" && u.Scheme != "https") || u.Host == "" {
		return false
	}
	if strings.EqualFold(u.Host, reqHost) {
		return true
	}
	defaultPort := "80"
	if u.Scheme == "https" {
		defaultPort = "443"
	}
	originHost, originPort := splitHostAndPort(u.Host, defaultPort)
	reqHostName, reqPort := splitHostAndPort(reqHost, defaultPort)
	if strings.EqualFold(originHost, reqHostName) && originPort == reqPort {
		return true
	}
	if isLoopbackHost(originHost) && isLoopbackHost(reqHostName) && originPort == reqPort {
		return true
	}
	return false
}

// wrapHTTPHandler enforces optional bearer-token authentication across all
// endpoints and rejects cross-origin browser requests on mutating endpoints.
func wrapHTTPHandler(next http.Handler, token string) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if token != "" && !bearerTokenMatch(r.Header.Get("Authorization"), token) {
			w.Header().Set("WWW-Authenticate", `Bearer realm="servicetalk"`)
			http.Error(w, "unauthorized", http.StatusUnauthorized)
			return
		}
		if isMutatingEndpoint(r.URL.Path) {
			if origin := r.Header.Get("Origin"); origin != "" && !isAllowedOrigin(origin, r.Host) {
				http.Error(w, "forbidden cross-origin request", http.StatusForbidden)
				return
			}
		}
		next.ServeHTTP(w, r)
	})
}

// authRoundTripper attaches the configured SMT_AUTH_TOKEN as a Bearer header on
// outgoing internal RPC requests when no Authorization header is already set.
type authRoundTripper struct {
	base http.RoundTripper
}

func (rt authRoundTripper) RoundTrip(req *http.Request) (*http.Response, error) {
	base := rt.base
	if base == nil {
		base = http.DefaultTransport
	}
	if tok := authToken(); tok != "" && req.Header.Get("Authorization") == "" {
		clone := req.Clone(req.Context())
		clone.Header.Set("Authorization", "Bearer "+tok)
		req = clone
	}
	return base.RoundTrip(req)
}
