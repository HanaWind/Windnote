// Prefer the QR tab to Tencent's desktop quick-login tab. This never selects
// an account or confirms access. The QR and consent stay in Tencent's frame.
(() => {
  if (window === window.top || location.origin !== 'https://graph.qq.com') return;
  // Tencent can briefly start on QR and select desktop sign-in after load.
  window.addEventListener(
    'load',
    () => {
      let tries = 0;
      const timer = setInterval(() => {
        if (++tries > 25) {
          clearInterval(timer);
          return;
        }
        const tab = Array.from(document.querySelectorAll('button.login-mode-switcher__item')).find(
          (el) => el.textContent.trim() === '扫码登录' && el.getClientRects().length,
        );
        if (tab && document.querySelector('.quick-login-panel__avatar-img')) {
          clearInterval(timer);
          tab.click();
        }
      }, 320);
    },
    { once: true },
  );
})();
