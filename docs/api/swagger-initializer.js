/* Local assets only: no CDN, remote validator, OAuth redirect or persisted tokens. */
window.onload = function () {
  window.ui = SwaggerUIBundle({
    dom_id: "#swagger-ui",
    urls: [
      { url: "./factoryd.openapi.json", name: "Factory API (factoryd)" },
      { url: "./model-gateway.openapi.json", name: "Model Gateway (factoryd)" },
      { url: "./factory-gui.openapi.json", name: "Desktop GUI (OAuth Loopback)" },
      { url: "./opencode.openapi.json", name: "OpenCode Service (Upstream)" },
    ],
    "urls.primaryName": "Factory API (factoryd)",
    presets: [SwaggerUIBundle.presets.apis, SwaggerUIStandalonePreset],
    layout: "StandaloneLayout",
    deepLinking: true,
    filter: true,
    docExpansion: "none",
    displayRequestDuration: true,
    persistAuthorization: false,
    validatorUrl: null,
    // The Factory intentionally has no browser CORS API. Enable only behind a
    // trusted same-origin development proxy (see README), never by default.
    supportedSubmitMethods: [],
  });
};
