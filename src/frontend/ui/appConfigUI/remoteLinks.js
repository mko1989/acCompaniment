// src/frontend/ui/appConfigUI/remoteLinks.js
// The HTTP remote's links in the App Configuration sidebar, and their Copy
// buttons (window.copyToClipboard).

import { configHttpRemoteLinksDiv } from './dom.js';
import { websocketBindingsModule } from './state.js';

async function loadHttpRemoteInfo() {
    if (!websocketBindingsModule || !configHttpRemoteLinksDiv) return;

    try {
        const remoteInfo = await websocketBindingsModule.invoke('get-http-remote-info');
        console.log('AppConfigUI: Received HTTP remote info:', remoteInfo);


        if (!remoteInfo.interfaces || remoteInfo.interfaces.length === 0) {
            configHttpRemoteLinksDiv.innerHTML = '<p class="small-text">No network interfaces found.</p>';
            return;
        }

        let linksHTML = '';
        remoteInfo.interfaces.forEach(iface => {
            linksHTML += `
                <div class="remote-link-item">
                    <div class="remote-link-info">
                        <div class="remote-link-interface">${iface.interface}</div>
                        <div class="remote-link-url">${iface.url}</div>
                    </div>
                    <button class="remote-link-copy" data-url="${iface.url}">Copy</button>
                </div>
            `;
        });

        configHttpRemoteLinksDiv.innerHTML = linksHTML;

        // Add event listeners to all copy buttons (event delegation)
        configHttpRemoteLinksDiv.querySelectorAll('.remote-link-copy').forEach(button => {
            button.addEventListener('click', function() {
                const url = this.getAttribute('data-url');
                if (url) {
                    window.copyToClipboard(url, this);
                }
            });
        });
    } catch (error) {
        console.error('AppConfigUI: Error loading HTTP remote info:', error);
        configHttpRemoteLinksDiv.innerHTML = '<p class="small-text">Error loading remote info.</p>';
    }
}

// Global function for copy to clipboard
window.copyToClipboard = async function(text, button) {
    const setBtn = (label, clsAdd, clsRemove) => {
        if (!button) return;
        const original = button.getAttribute('data-original-label') || button.textContent;
        if (!button.getAttribute('data-original-label')) button.setAttribute('data-original-label', original);
        button.textContent = label;
        if (clsAdd) button.classList.add(clsAdd);
        if (clsRemove) button.classList.remove(clsRemove);
        setTimeout(() => {
            button.textContent = original;
            if (clsAdd) button.classList.remove(clsAdd);
        }, 2000);
    };

    // In browser, use browser clipboard API (Electron API not available)
    try {
        if (navigator.clipboard && navigator.clipboard.writeText) {
            await navigator.clipboard.writeText(text);
            setBtn('Copied!', 'copied');
            return;
        }
    } catch (error) {
        console.warn('Browser clipboard API failed, trying execCommand fallback:', error);
    }

    // Last resort: use textarea + execCommand
    try {
        const textarea = document.createElement('textarea');
        textarea.value = text;
        textarea.style.position = 'fixed';
        textarea.style.left = '-9999px';
        textarea.style.opacity = '0';
        document.body.appendChild(textarea);
        textarea.focus();
        textarea.select();

        const ok = document.execCommand('copy');
        document.body.removeChild(textarea);

        if (ok) {
            setBtn('Copied!', 'copied');
        } else {
            setBtn('Failed');
            console.error('All clipboard methods failed');
        }
    } catch (error) {
        console.error('Failed to copy to clipboard:', error);
        setBtn('Failed');
    }
};

export { loadHttpRemoteInfo };
