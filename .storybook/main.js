export default {
  framework: "@storybook/react-vite",
  stories: ["../web/**/*.stories.jsx"],
  core: { disableTelemetry: true },
  async viteFinal(config) {
    // The component explorer uses fixtures and should never proxy service calls.
    if (config.server) delete config.server.proxy;
    return config;
  },
};
