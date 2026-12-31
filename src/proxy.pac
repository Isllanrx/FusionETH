function FindProxyForURL(url, host) {
  if (isPlainHostName(host) ||
      host === "localhost" ||
      shExpMatch(host, "*.local") ||
      shExpMatch(host, "127.*") ||
      shExpMatch(host, "10.*") ||
      shExpMatch(host, "192.168.*") ||
      /^172\.(1[6-9]|2\d|3[01])\./.test(host)) {
    return "DIRECT";
  }
  return "PROXY 127.0.0.1:17890; DIRECT";
}
