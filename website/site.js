function choices(selector, change) {
  const buttons = [...document.querySelectorAll(selector)];
  buttons.forEach((button, i) => button.addEventListener('click', () => {
    buttons.forEach(b => b.setAttribute('aria-pressed',String(b===button)));
    change(i);
  }));
}
choices('.picker button', i => {
  document.getElementById('reader').textContent = i ? 'Engineer · 2 unread' : 'Reviewer · 1 unread';
  document.getElementById('result').textContent = i
    ? 'Acknowledged through #1. The next catch_up returns #2 and #3 as new updates.'
    : 'Acknowledged through #2. The next catch_up returns #3 as a new update.';
});
const copy=document.getElementById('copy');
const panels=['rust','install','local'].map(id=>document.getElementById(id));
choices('.controls div button', i=>{
  panels.forEach((panel,index)=>panel.hidden=i!==index);
  copy.querySelector('span').textContent='Copy';
  copy.setAttribute('aria-label','Copy commands');
});
copy.addEventListener('click',async()=>{
  const text=panels.find(p=>!p.hidden).querySelector('pre:last-of-type code').textContent;
  try {
    await navigator.clipboard.writeText(text);
    copy.querySelector('span').textContent='Copied';
    setTimeout(()=>copy.querySelector('span').textContent='Copy',2000);
  } catch {
    window.prompt('Copy this text',text);
  }
});