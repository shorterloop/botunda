function choices(selector, change) {
  const buttons = [...document.querySelectorAll(selector)];
  buttons.forEach((button, i) => button.addEventListener('click', () => {
    buttons.forEach(b => b.setAttribute('aria-pressed',String(b===button)));
    change(i);
  }));
}
choices('.picker button', i => {
  document.getElementById('snippet').hidden = i !== 0;
  document.getElementById('log').hidden = i === 0;
  if (!i) return;
  document.getElementById('reader').textContent = i === 2 ? 'Engineer · First read' : 'Reviewer · Next read';
  document.getElementById('result').textContent = i === 2
    ? 'The engineer sees question #1 and answer #2 as updates, plus decision #3 in shared memory.'
    : 'The reviewer answered #1. The next catch_up includes decision #3 in shared memory.';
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