// Adds a link back to the Pr1sme landing page in the book's top bar.
(function () {
  var bar = document.querySelector('#mdbook-menu-bar .left-buttons, #menu-bar .left-buttons');
  if (!bar) return;
  var a = document.createElement('a');
  a.className = 'pr1sme-home';
  a.href = path_to_root + '../';
  a.title = 'Pr1sme home page';
  a.setAttribute('aria-label', 'Pr1sme home page');
  var img = document.createElement('img');
  img.src = path_to_root + '../assets/logo.svg';
  img.alt = '';
  a.appendChild(img);
  a.appendChild(document.createTextNode('Home'));
  bar.appendChild(a);
})();
