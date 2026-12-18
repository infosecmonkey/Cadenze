// Cadenze site: mobile menu, OS-aware download button, footer year.
// No tracking and no network requests.
(function () {
  var toggle = document.querySelector('.nav-toggle');
  var links = document.querySelector('.nav-links');
  if (toggle && links) {
    toggle.addEventListener('click', function () {
      var open = links.classList.toggle('open');
      toggle.setAttribute('aria-expanded', open ? 'true' : 'false');
    });
    links.querySelectorAll('a').forEach(function (a) {
      a.addEventListener('click', function () {
        links.classList.remove('open');
        toggle.setAttribute('aria-expanded', 'false');
      });
    });
  }

  // Name the visitor's OS on the hero button and highlight its download card.
  var ua = ((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || navigator.userAgent || '').toLowerCase();
  var os = null, label = null;
  if (ua.indexOf('mac') > -1) { os = 'mac'; label = 'macOS'; }
  else if (ua.indexOf('win') > -1) { os = 'win'; label = 'Windows'; }
  else if (ua.indexOf('linux') > -1 && ua.indexOf('android') === -1) { os = 'linux'; label = 'Linux'; }

  if (os) {
    var btn = document.getElementById('hero-download');
    var note = document.getElementById('hero-note');
    if (btn) btn.textContent = 'Download for ' + label;
    var others = ['macOS', 'Windows', 'Linux'].filter(function (x) { return x !== label; });
    if (note) note.textContent = 'Free and open source. Also for ' + others.join(' and ') + '.';
    var card = document.querySelector('.dl[data-os="' + os + '"]');
    if (card) card.classList.add('recommended');
  }

  var y = document.getElementById('year');
  if (y) y.textContent = new Date().getFullYear();
})();
