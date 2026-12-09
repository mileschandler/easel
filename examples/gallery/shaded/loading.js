function draw(t) {
  clear("#101827");
  rect(-5,-5,330,190,{linear:[0,0,0,1],stops:["#263449","#19273b","#0e192b"]});
  rect(35,55,250,70,shade("#455771","#273952","#192638"));
  line(43,57,278,57,"#728097",1);
  for(const x of [44,276]) { circle(x,118,2,"#172638");line(x-1,117,x+1,117,"#708393",1); }
  text(160,75,"LOADING",18,"#fff","center");
  const p=Math.min(1,t/10), w=220*p;
  rect(50,88,220,14,"#0b1220");
  rect(50,88,w,14,shade("#c4edb9","#70ba91","#397683"));
  if(w>5) {
    line(53,90,50+w-3,90,"#c4edc1",1);
    for(let x=58;x<50+w-3;x+=12) line(x,98,x+3,95,"#72b79e",1);
  }
  text(160,120,Math.round(p*100)+"%",12,"#fff","center");
  const s=p>=1?"done":p<.25?"connecting":p<.70?"downloading":"installing";
  text(160,145,s,10,"#aebbd0","center");
  if(p<1){
    const a=t*5, cx=160+Math.cos(a)*18, cy=35+Math.sin(a)*18;
    for(let i=0;i<8;i++){
      const q=(i/8)*Math.PI*2, z=(i+Math.floor(t*8))%8;
      circle(cx+Math.cos(q)*10,cy+Math.sin(q)*10,2,z==0?"#fff":"#52627a");
    }
  } else {
    circle(160,35,10,shade("#c4edb9","#70ba91","#397683","round"));
    line(155,35,159,39,"#102018",2);
    line(159,39,166,30,"#102018",2);
  }
}
