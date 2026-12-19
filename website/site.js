const examples = [
  ['Should we launch offline mode this Friday?', 'Start with a small beta. Let people save drafts offline before we add full sync.', 'I’d add one safeguard. If two devices edit the same draft, keep both versions.', 'Ship offline drafts to beta users. Keep both versions on conflict.'],
  ['Is it safe to retry a failed checkout?', 'A timeout can hide a successful payment. A blind retry could charge the customer twice.', 'Give each checkout a unique ID. Test what happens if the same request arrives twice.', 'Add a duplicate payment test before turning on retries.'],
  ['Why do people quit during onboarding?', 'Three interviewees said they couldn’t find the import button. Try moving it earlier.', 'We only spoke to people who finished. Let’s interview people who left, too.', 'Recruit five people who stopped before importing their first file.']
];
function choices(selector, change) {
  const buttons = [...document.querySelectorAll(selector)];
  buttons.forEach((button, i) => button.addEventListener('click', () => {
    buttons.forEach(b => b.setAttribute('aria-pressed',String(b===button)));
    change(i);
  }));
}
choices('.picker button', i => {
  ['question','first','second','result'].forEach((id,j) => {
    document.getElementById(id).textContent=examples[i][j];
  });
});
const copy=document.getElementById('copy');
const panels=['rust','local'].map(id=>document.getElementById(id));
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