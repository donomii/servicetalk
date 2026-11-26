package main

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestResolveListenAddrDefaultsToLoopback(t *testing.T) {
	t.Setenv(bindHostVar, "")
	host, addr := resolveListenAddr("", 8000)
	if host != "127.0.0.1" || addr != "127.0.0.1:8000" {
		t.Fatalf("default resolveListenAddr = (%q, %q), want (127.0.0.1, 127.0.0.1:8000)", host, addr)
	}

	host, addr = resolveListenAddr("", 8001)
	if host != "127.0.0.1" || addr != "127.0.0.1:8001" {
		t.Fatalf("default worker resolveListenAddr = (%q, %q), want (127.0.0.1, 127.0.0.1:8001)", host, addr)
	}

	// Explicit --bind / --listen override.
	host, addr = resolveListenAddr("0.0.0.0", 8000)
	if host != "0.0.0.0" || addr != "0.0.0.0:8000" {
		t.Fatalf("explicit host override = (%q, %q), want (0.0.0.0, 0.0.0.0:8000)", host, addr)
	}

	host, addr = resolveListenAddr("0.0.0.0:9100", 8000)
	if host != "0.0.0.0" || addr != "0.0.0.0:9100" {
		t.Fatalf("explicit host:port override = (%q, %q), want (0.0.0.0, 0.0.0.0:9100)", host, addr)
	}

	t.Setenv(bindHostVar, "0.0.0.0")
	host, addr = resolveListenAddr("", 8000)
	if host != "0.0.0.0" || addr != "0.0.0.0:8000" {
		t.Fatalf("SMT_BIND override = (%q, %q), want (0.0.0.0, 0.0.0.0:8000)", host, addr)
	}
}

func TestIsLoopbackHost(t *testing.T) {
	for _, h := range []string{"127.0.0.1", "127.0.0.2", "::1", "[::1]", "localhost", "LOCALHOST"} {
		if !isLoopbackHost(h) {
			t.Errorf("isLoopbackHost(%q) = false, want true", h)
		}
	}
	for _, h := range []string{"", "0.0.0.0", "::", "192.168.1.10", "example.com"} {
		if isLoopbackHost(h) {
			t.Errorf("isLoopbackHost(%q) = true, want false", h)
		}
	}
}

func TestDefaultHttpServerBindHost(t *testing.T) {
	t.Setenv(httpServerBindVar, "")
	t.Setenv(bindHostVar, "")
	if got := defaultHttpServerBindHost(); got != "127.0.0.1" {
		t.Fatalf("defaultHttpServerBindHost() = %q, want 127.0.0.1", got)
	}
	t.Setenv(httpServerBindVar, "0.0.0.0")
	if got := defaultHttpServerBindHost(); got != "0.0.0.0" {
		t.Fatalf("defaultHttpServerBindHost() with SMT_HTTP_BIND = %q, want 0.0.0.0", got)
	}
}

func TestBearerTokenAuthCoordinatorAndWorker(t *testing.T) {
	const secret = "test-secret-token-123"
	coordHandler := (&Coordinator{}).newHTTPHandler(secret)
	workerHandler := (&Worker{}).newHTTPHandler(secret)

	for name, h := range map[string]http.Handler{
		"coordinator": coordHandler,
		"worker":      workerHandler,
	} {
		// Missing header -> 401
		req := httptest.NewRequest(http.MethodGet, "http://127.0.0.1:8000/ping", nil)
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, req)
		if rec.Code != http.StatusUnauthorized {
			t.Errorf("%s missing auth: status = %d, want 401", name, rec.Code)
		}
		if !strings.Contains(rec.Header().Get("WWW-Authenticate"), "Bearer") {
			t.Errorf("%s missing WWW-Authenticate Bearer header", name)
		}

		// Wrong token -> 401
		req = httptest.NewRequest(http.MethodGet, "http://127.0.0.1:8000/ping", nil)
		req.Header.Set("Authorization", "Bearer wrong-token")
		rec = httptest.NewRecorder()
		h.ServeHTTP(rec, req)
		if rec.Code != http.StatusUnauthorized {
			t.Errorf("%s wrong token: status = %d, want 401", name, rec.Code)
		}

		// Wrong scheme -> 401
		req = httptest.NewRequest(http.MethodGet, "http://127.0.0.1:8000/ping", nil)
		req.Header.Set("Authorization", "Basic "+secret)
		rec = httptest.NewRecorder()
		h.ServeHTTP(rec, req)
		if rec.Code != http.StatusUnauthorized {
			t.Errorf("%s wrong scheme: status = %d, want 401", name, rec.Code)
		}

		// Valid token -> 200
		req = httptest.NewRequest(http.MethodGet, "http://127.0.0.1:8000/ping", nil)
		req.Header.Set("Authorization", "Bearer "+secret)
		rec = httptest.NewRecorder()
		h.ServeHTTP(rec, req)
		if rec.Code != http.StatusOK {
			t.Errorf("%s valid token: status = %d, want 200", name, rec.Code)
		}
	}
}

func TestShutdownRequiresPost(t *testing.T) {
	for name, h := range map[string]http.Handler{
		"coordinator": (&Coordinator{}).newHTTPHandler(""),
		"worker":      (&Worker{}).newHTTPHandler(""),
	} {
		for _, method := range []string{http.MethodGet, http.MethodPut, http.MethodDelete} {
			req := httptest.NewRequest(method, "http://127.0.0.1:8000/shutdown", nil)
			rec := httptest.NewRecorder()
			h.ServeHTTP(rec, req)
			if rec.Code != http.StatusMethodNotAllowed {
				t.Errorf("%s %s /shutdown: status = %d, want 405", name, method, rec.Code)
			}
			if got := rec.Header().Get("Allow"); got != http.MethodPost {
				t.Errorf("%s %s /shutdown: Allow = %q, want POST", name, method, got)
			}
		}
	}
}

func TestCrossOriginRejectionOnMutatingEndpoints(t *testing.T) {
	okHandler := http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusOK)
	})
	h := wrapHTTPHandler(okHandler, "")

	for _, ep := range mutatingEndpoints {
		// Cross-origin rejected
		for _, badOrigin := range []string{
			"https://evil.example",
			"http://evil.example:8000",
			"null",
			"http://127.0.0.1:9999",
		} {
			req := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:8000"+ep, nil)
			req.Header.Set("Origin", badOrigin)
			rec := httptest.NewRecorder()
			h.ServeHTTP(rec, req)
			if rec.Code != http.StatusForbidden {
				t.Errorf("POST %s with Origin %q: status = %d, want 403", ep, badOrigin, rec.Code)
			}
		}

		// Same-origin and loopback alias on same port allowed
		for _, goodOrigin := range []string{
			"",
			"http://127.0.0.1:8000",
			"http://localhost:8000",
			"http://[::1]:8000",
		} {
			req := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:8000"+ep, nil)
			if goodOrigin != "" {
				req.Header.Set("Origin", goodOrigin)
			}
			rec := httptest.NewRecorder()
			h.ServeHTTP(rec, req)
			if rec.Code != http.StatusOK {
				t.Errorf("POST %s with Origin %q: status = %d, want 200", ep, goodOrigin, rec.Code)
			}
		}
	}

	// Non-mutating endpoint (/ping) is not blocked by Origin header
	req := httptest.NewRequest(http.MethodGet, "http://127.0.0.1:8000/ping", nil)
	req.Header.Set("Origin", "https://evil.example")
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Errorf("GET /ping with cross-origin: status = %d, want 200", rec.Code)
	}
}

func TestAuthRoundTripperAttachesBearerToken(t *testing.T) {
	t.Setenv(authTokenVar, "rpc-secret")
	var gotAuth string
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		gotAuth = r.Header.Get("Authorization")
		w.WriteHeader(http.StatusOK)
	}))
	defer srv.Close()

	client := &http.Client{Transport: authRoundTripper{base: srv.Client().Transport}}
	resp, err := client.Get(srv.URL)
	if err != nil {
		t.Fatal(err)
	}
	resp.Body.Close()
	if gotAuth != "Bearer rpc-secret" {
		t.Fatalf("Authorization header = %q, want %q", gotAuth, "Bearer rpc-secret")
	}
}
