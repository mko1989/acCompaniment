// A dismissible banner across the top of the app, for problems the server
// reports that the operator must see (audio device gone, ...).

function showErrorBanner(message) {
    let banner = document.getElementById('errorBanner');
    if (!banner) {
        banner = document.createElement('div');
        banner.id = 'errorBanner';
        banner.setAttribute('role', 'alert');
        const text = document.createElement('span');
        text.id = 'errorBannerText';
        const closeBtn = document.createElement('button');
        closeBtn.textContent = '✕';
        closeBtn.title = 'Dismiss';
        closeBtn.setAttribute('aria-label', 'Dismiss');
        closeBtn.addEventListener('click', () => banner.remove());
        banner.appendChild(text);
        banner.appendChild(closeBtn);
        document.getElementById('appContainer').prepend(banner);
    }
    document.getElementById('errorBannerText').textContent = message;
}

export { showErrorBanner };
