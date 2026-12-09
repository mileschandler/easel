function draw(t) {
  clear("#172137");
  rect(-5,-5,330,190,{linear:[0,0,0,1],stops:["#263449","#19273b","#0e192b"]});
  rect(22,18,276,144,shade("#415670","#293b54","#19283e"));
  rect(30,26,260,128,shade("#243449","#152439","#101b2c"));
  line(31,27,288,27,"#7a8294",1);
  for(const x of [37,282]) {circle(x,32,2,"#485669");line(x-1,31,x+1,31,"#99a3ad",1);}
  text(42,54,"EASEL",12,"#ffc36b");
  const title = "easel: graphics for agents";
  const n = Math.min(title.length, Math.floor(t * 7));
  text(42,75,title.slice(0,n),14,"#fff");
  if (n < title.length && Math.floor(t * 2) % 2 === 0) {
    rect(43 + n * 8,63,2,18,shade("#ffe99c","#e8a25f","#9d5660"));
  }
  const bullets = [
    "• draw scenes with simple code",
    "• animate one frame at a time",
    "• make ideas visible"
  ];
  for (let i = 0; i < 3; i++) {
    const start = 4.2 + i * 1.5;
    const p = Math.max(0, Math.min(1, (t - start) * 3));
    if (p > 0) {
      text(48,95 + i * 15,bullets[i].slice(0,Math.floor(bullets[i].length * p)),10,"#b8d7ff");
    }
  }
  line(42,137,278,137,"#3d587d",1);
  text(160,147,"a tiny canvas for big ideas",9,"#7894ba","center");
}
