# SSAP TLS fixtures

The DER certificate and PKCS#8 private key are public, test-only fixtures for local mock TV
servers. They are never packaged or used by Luma at runtime. Tests cover TLS 1.2/1.3 with a
self-signed certificate without contacting a TV or a real remote-control service.
