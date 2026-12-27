(() => {
    if (self !== top || !['https://music.yandex.ru', 'https://music.yandex.com'].includes(location.origin)) return;
    if (document.getElementById('smooth-music-nav')) return;
    const style = document.createElement('style');
    style.id = 'smooth-music-nav';
    style.textContent = `
        [class*="NavbarDesktop_logoWrapper__"],
        [class*="NavbarDesktopAnimatedDownloadBarEnlarged_root__"],
        [class*="SideAdvertBanner_root__"],
        [class*="VideoAd_root__"] { display: none !important; }
    `;
    document.head.append(style);
})()
