function draw(t) {
  clear("#362b37");
  rect(-6,-6,332,192,{linear:[0,0,0,1],stops:["#443746","#695051","#99765b"]});
  ellipse(163,162,130,7,"#574144");
  const timber=shade("#edc586","#b57f4e","#734b42");
  const side=shade("#dbad6d","#aa7049","#684446");
  function rail(x,y,w,h,vertical=false) {
    rect(x+2,y+3,w,h,"#563d3d");
    rect(x,y,w,h,vertical?side:timber);
    const length=vertical?h:w;
    for(let i=4;i<length-9;i+=13) {
      if(vertical) {const dx=3+i%6;line(x+dx,y+i,x+dx+1,y+i+7,"#986345",1);}
      else {const dy=3+i%5;line(x+i,y+dy,x+i+8,y+dy-1,"#9a684b",1);}
    }
  }
  rail(30,14,260,14);rail(38,145,244,12);
  rail(31,20,15,143,true);rail(274,20,15,143,true);
  for(const x of [38,281]) for(const y of [21,149]){
    circle(x,y,3,"#543a38");circle(x-1,y-1,2,"#c59a70");
  }
  for(let i=0;i<54;i++){
    const x=54+i*4;
    line(x,28,x,147,i%2?"#c8b09a":"#908282",1);
  }
  const rows=Math.min(44,Math.floor(t*3.7)), edgeY=145-rows*2;
  const yarns=[[0xc87765,0xe6a18a,0x9d5559],[0xedbf73,0xf5d28b,0xc08d60],[0x537778,0x81a699,0x3e6169]];
  const stripes=[0,0,0,1,1,2,2,1];
  if(rows>0) bitmap(54,edgeY,106,rows,(x,y)=>{
    const row=rows-1-y;
    const yarn=yarns[stripes[Math.floor(row/2)%8]];
    const warp=(x+2*(row%2))%4;
    return yarn[warp===0 ? 1 : warp===3 ? 2 : 0];
  },2);
  const beat=(t%1.4)/1.4, swing=.5-.5*Math.cos(beat*2*Math.PI);
  const tap=edgeY-7+Math.max(0,Math.sin(beat*Math.PI*2-1))*5;
  rail(46,tap,228,6);
  const sx=61+195*swing, sy=edgeY-15;
  poly([[sx-13,sy],[sx-7,sy-4],[sx+8,sy-4],[sx+14,sy],[sx+8,sy+3],[sx-8,sy+3]],"#704542");
  poly([[sx-12,sy],[sx-6,sy-3],[sx+7,sy-3],[sx+12,sy]],"#e5ac71");
  rect(sx-3,sy-2,8,3,"#d46f62");line(sx-2,sy-2,sx+3,sy-2,"#f8c29a",1);
}
