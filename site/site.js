// The page works without this file. It adds: the clock in the bar, the bar hiding while you scroll
// down (back when you scroll up, like the shell's auto-hide), sections fading in as they come into
// view, and the copy buttons. It asks no server for anything and stores nothing.
(function () {
  'use strict';
  document.documentElement.classList.add('js');

  var clock = document.getElementById('clock');
  if (clock) {
    var two = function (n) { return (n < 10 ? '0' : '') + n; };
    var tick = function () { var d = new Date(); clock.textContent = two(d.getHours()) + ':' + two(d.getMinutes()) + ':' + two(d.getSeconds()); };
    tick();
    clock.hidden = false;
    setInterval(tick, 1000);
  }

  var bar = document.getElementById('bar');
  if (bar) {
    var last = window.scrollY;
    var queued = false;
    window.addEventListener('scroll', function () {
      if (queued) { return; }
      queued = true;
      requestAnimationFrame(function () {
        queued = false;
        var y = window.scrollY;
        if (Math.abs(y - last) < 6) { return; }
        bar.classList.toggle('away', y > last && y > 200 && !bar.contains(document.activeElement));
        last = y;
      });
    }, { passive: true });
  }

  var shown = document.querySelectorAll('.reveal');
  if ('IntersectionObserver' in window) {
    var seen = new IntersectionObserver(function (entries) {
      entries.forEach(function (e) {
        if (e.isIntersecting) { e.target.classList.add('seen'); seen.unobserve(e.target); }
      });
    }, { rootMargin: '0px 0px -8% 0px' });
    Array.prototype.forEach.call(shown, function (el) { seen.observe(el); });
  } else {
    Array.prototype.forEach.call(shown, function (el) { el.classList.add('seen'); });
  }

  var buttons = document.querySelectorAll('button[data-copy]');
  Array.prototype.forEach.call(buttons, function (button) {
    var source = document.getElementById(button.getAttribute('data-copy'));
    if (!source) { return; }
    button.hidden = false;
    var said = function (word) {
      button.textContent = word;
      setTimeout(function () { button.textContent = 'Copy'; }, 1600);
    };
    // (no clipboard here: the command is selected instead, ready for Ctrl+C)
    var select = function () {
      var range = document.createRange();
      range.selectNodeContents(source);
      var picked = window.getSelection();
      picked.removeAllRanges();
      picked.addRange(range);
      said('Selected');
    };
    button.addEventListener('click', function () {
      var text = source.textContent.trim();
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).then(function () { said('Copied'); }, select);
      } else {
        select();
      }
    });
  });
})();
